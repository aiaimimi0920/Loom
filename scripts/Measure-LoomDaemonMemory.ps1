[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$DaemonExe,
    [ValidateSet('Empty', 'Surface', 'DenseSurface', 'Canvas')][string]$Fixture = 'Empty'
)

# Measure one production daemon, not its desktop or the process running this probe.
# All fixtures are synthetic. Each run owns a new profile, loopback port and process handle.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'LoomSmokePorts.ps1')
. (Join-Path $PSScriptRoot 'LoomReleaseLayout.ps1')
$exe = (Get-Item -LiteralPath $DaemonExe).FullName
$repo = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
$evidence = Join-Path $repo ("target/runtime-smoke/daemon-memory/" + [guid]::NewGuid().ToString('N'))
$run = [IO.Path]::GetFullPath((Join-Path $evidence 'profile'))
Assert-LoomPathHasNoReparsePoints -RootPath $repo -Path $run
if (Test-Path -LiteralPath $evidence) { throw 'Refusing to reuse a measurement directory.' }
$control = Join-Path $run 'control'
$session = Join-Path $run 'appdata/Otter/session.json'
$utf8 = [Text.UTF8Encoding]::new($false)
foreach ($dir in @($control, (Split-Path $session), (Join-Path $run 'localappdata'),
    (Join-Path $run 'config'), (Join-Path $run 'temp'))) {
    [void][IO.Directory]::CreateDirectory($dir)
}

$surfaceBytes = 0
$surfaceSha256 = $null
$denseTool = Join-Path $PSScriptRoot 'daemon-memory/dense_surface.py'
if ($Fixture -eq 'Surface') {
    # A legitimate app-owned state string: it is not shown in /status or canvas responses.
    # A simple payload makes the byte cost of a second serialized copy easy to distinguish.
    $dir = [IO.Directory]::CreateDirectory((Join-Path $control 'surface-instances'))
    $id = 'instance:synthetic'
    $row = [ordered]@{
        descriptor = [ordered]@{ instanceId=$id; artId='fixture.publisher/app'; artVersion='1.0.0';
            packageDigest=('a' * 64); instanceMode='independent'; stateSchemaVersion=1; persistence='persistent' }
        authoritativeState = @{ text = ('S' * 22MB) }; createdAtMs = 1; updatedAtMs = 1
    }
    $path = Join-Path $dir.FullName 'instances.json'
    [IO.File]::WriteAllText($path, (ConvertTo-Json ([ordered]@{schemaVersion=1; instances=@{$id=$row}}) -Depth 8 -Compress), $utf8)
    $surfaceBytes = (Get-Item -LiteralPath $path).Length
    $surfaceSha256 = (Get-FileHash -LiteralPath $path).Hash
} elseif ($Fixture -eq 'DenseSurface') {
    $dir = [IO.Directory]::CreateDirectory((Join-Path $control 'surface-instances'))
    $path = Join-Path $dir.FullName 'instances.json'
    & python -I $denseTool write $path
    if ($LASTEXITCODE -ne 0) { throw 'Could not generate the synthetic Surface records.' }
    $surfaceBytes = (Get-Item -LiteralPath $path).Length
    $surfaceSha256 = (Get-FileHash -LiteralPath $path).Hash
}
$node = [ordered]@{id='image'; type='sticker'; x=0; y=0; w=20; h=20}
if ($Fixture -eq 'Canvas') {
    # Opaque edit metadata, deliberately not a user's image or an API response field.
    $node.annotationState = @{elements=@(@{text=('C' * 5MB)})}
}
[IO.File]::WriteAllText($session, (ConvertTo-Json ([ordered]@{stickers=@($node); links=@()}) -Compress -Depth 8), $utf8)

$port = Get-LoomSmokePort
$url = "http://127.0.0.1:$port"
$start = [Diagnostics.ProcessStartInfo]::new()
$start.FileName = $exe
$start.WorkingDirectory = $run
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
# Allowlist system variables: do not inherit real account, package, proxy or discovery settings.
$start.EnvironmentVariables.Clear()
foreach ($name in @('SystemRoot','windir','SystemDrive','COMSPEC','OS','PROCESSOR_ARCHITECTURE','NUMBER_OF_PROCESSORS')) {
    $value = [Environment]::GetEnvironmentVariable($name)
    if ($value) { $start.EnvironmentVariables[$name] = $value }
}
$vars = @{
    PATH=(Join-Path $env:SystemRoot 'System32'); USERPROFILE=$run; HOME=$run
    APPDATA=(Join-Path $run 'appdata'); LOCALAPPDATA=(Join-Path $run 'localappdata')
    TEMP=(Join-Path $run 'temp'); TMP=(Join-Path $run 'temp')
    LOOM_DAEMON_HOST='127.0.0.1'; LOOM_DAEMON_PORT="$port"
    LOOM_CONTROL_PLANE_ROOT=$control; LOOM_CONFIGURATION_ROOT=(Join-Path $run 'config')
    LOOM_RUN_STORE_PATH=(Join-Path $control 'runs/loom-runs.sqlite3')
    LOOM_CAPABILITY_MANIFEST_DIR=(Join-Path $run 'appdata/Neuro/capabilities')
    LOOM_DISCOVER_LOCAL_DISPLAYS='0'; LOOM_OTTER_SESSION_PATH=$session
    LOOM_LOG_DIR=(Join-Path $run 'logs')
}
foreach ($name in $vars.Keys) { $start.EnvironmentVariables[$name] = $vars[$name] }

function Measure-Phase($label) {
    $proc.Refresh()
    if ($proc.HasExited) { throw 'Fixture daemon exited during measurement.' }
    # The Windows provider can cancel an individual query while rebuilding its process list.
    # Retry only the read (never restart the daemon); a missing/foreign sample is still an error.
    for ($retry = 0; ; $retry++) {
        try {
            $counter = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($proc.Id)"
            break
        } catch [Microsoft.Management.Infrastructure.CimException] {
            if ($retry -ge 2 -or $proc.HasExited) { throw }
            Start-Sleep -Milliseconds 150
        }
    }
    $proc.Refresh()
    if (!$counter -or $counter.IDProcess -ne $proc.Id -or $proc.HasExited) {
        throw 'Missing daemon performance counter or the sampled process exited.'
    }
    [ordered]@{ phase=$label; privateWS=[long]$counter.WorkingSetPrivate; totalWS=[long]$counter.WorkingSet
        privateBytes=[long]$counter.PrivateBytes; peakCommit=$proc.PeakPagedMemorySize64
        peakTotalWS=$proc.PeakWorkingSet64; threads=[int]$counter.ThreadCount
        cpuMs=$proc.TotalProcessorTime.TotalMilliseconds; counterRetries=$retry }
}

$samples = @()
$tokenPath = Join-Path $control 'daemon-token'
$report = Join-Path $evidence 'measurements.json'
$proc = [Diagnostics.Process]::Start($start)
try {
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    $headers = $null
    while ($deadline.Elapsed.TotalSeconds -lt 45) {
        if ($proc.HasExited) { throw "Fixture daemon exited with $($proc.ExitCode) before ready." }
        if ([IO.File]::Exists($tokenPath)) {
            $headers = @{ Authorization = 'Bearer ' + [IO.File]::ReadAllText($tokenPath).Trim() }
            try { $health = Invoke-RestMethod "$url/health" -MaximumRedirection 0 -TimeoutSec 2 } catch { $health = $null }
            if ($health -and $health.status -eq 'ok') { break }
        }
        Start-Sleep -Milliseconds 100
    }
    if (!$headers -or $deadline.Elapsed.TotalSeconds -ge 45) { throw 'Isolated daemon readiness timed out.' }
    $owner = @(Get-NetTCPConnection -LocalAddress '127.0.0.1' -LocalPort $port -State Listen)
    if ($owner.Count -ne 1 -or $owner[0].OwningProcess -ne $proc.Id) { throw 'Unexpected loopback listener.' }
    $status = Invoke-RestMethod "$url/status" -Headers $headers -MaximumRedirection 0 -TimeoutSec 5
    if ($status.status -ne 'ready' -or $status.pid -ne $proc.Id -or $status.executablePath -ne $exe) {
        throw 'Unexpected status, PID or executable; discard sample.'
    }
    $samples += Measure-Phase 'ready'
    $null = Invoke-RestMethod "$url/status" -Headers $headers -MaximumRedirection 0 -TimeoutSec 5
    $samples += Measure-Phase 'status-repeat'
    foreach ($phase in @('canvas-first','canvas-repeat')) {
        $canvas = Invoke-RestMethod "$url/v1/hook-bridge/canvas" -Headers $headers -MaximumRedirection 0 -TimeoutSec 10
        if (!$canvas.available -or @($canvas.nodes).Count -ne 1 -or $canvas.nodes[0].id -ne 'image') {
            throw 'Did not read the isolated canvas fixture.'
        }
        $samples += Measure-Phase $phase
    }
    Start-Sleep -Seconds 2
    $samples += Measure-Phase 'settled'
    if ($Fixture -eq 'Surface') {
        # A large response itself allocates; check it only AFTER the last memory sample.
        $record = Invoke-RestMethod "$url/v1/surfaces/instances/$id" -Headers $headers -MaximumRedirection 0 -TimeoutSec 20
        if ($record.descriptor.instanceId -ne $id -or $record.authoritativeState.text -cne $row.authoritativeState.text) {
            throw 'Persisted Surface state did not round-trip.'
        }
    } elseif ($Fixture -eq 'DenseSurface') {
        $oneUrl = "$url/v1/surfaces/instances/instance:fixture-00"
        foreach ($phase in @('after-single', 'after-single-repeat')) {
            $single = Invoke-RestMethod $oneUrl -Headers $headers -MaximumRedirection 0 -TimeoutSec 10
            if ($single.descriptor.instanceId -cne 'instance:fixture-00' -or
                @($single.authoritativeState.measurements).Count -ne 370 -or
                $single.authoritativeState.measurements[369].sample -cne 'measurement-00-369') {
                throw 'Requested Surface record did not recover its own full payload.'
            }
            $samples += Measure-Phase $phase
        }
        $response = Join-Path $run 'full-list.json'
        $timer = [Diagnostics.Stopwatch]::StartNew()
        Invoke-WebRequest "$url/v1/surfaces/instances" -Headers $headers -UseBasicParsing `
            -OutFile $response -MaximumRedirection 0 -TimeoutSec 30
        $timer.Stop()
        $after = Measure-Phase 'after-full-list'
        $after.listMs = $timer.ElapsedMilliseconds
        $samples += $after
        & python -I $denseTool verify $response
        if ($LASTEXITCODE -ne 0) { throw 'Incomplete dense Surface response.' }
    }
    $result = [ordered]@{ fixture=$Fixture; exe=$exe; sha256=(Get-FileHash -LiteralPath $exe).Hash
        surfaceBytes=$surfaceBytes; surfaceSha256=$surfaceSha256; canvasSha256=(Get-FileHash -LiteralPath $session).Hash
        canvasBytes=(Get-Item -LiteralPath $session).Length; samples=$samples }
    [IO.File]::WriteAllText($report, (ConvertTo-Json $result -Depth 5), $utf8)
} finally {
    try { if (!$proc.HasExited) { $proc.Kill(); $proc.WaitForExit() } } finally { $proc.Dispose() }
    # Even a failed counter sample must not leave the private token and synthetic payload behind.
    Assert-LoomPathHasNoReparsePoints -RootPath $repo -Path $run
    [void](Get-LoomSafeDescendantFiles -RootPath $run)
    Remove-Item -LiteralPath $run -Recurse -Force
}
Write-Output $report
