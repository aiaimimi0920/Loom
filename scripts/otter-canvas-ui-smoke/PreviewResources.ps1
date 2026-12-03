# Sample the isolated process tree while the separate DOM driver loads, leaves and revisits the canvas.
function Get-PreviewProcessTree {
    $tree = @(Get-CimInstance Win32_Process -Property Name,ProcessId,ParentProcessId,CreationDate,CommandLine)
    $owned = @($tree | Where-Object ProcessId -eq $desktopPid)
    while ($true) {
        $next = @(foreach ($parent in $owned) {
            $tree | Where-Object { $_.ParentProcessId -eq $parent.ProcessId -and
                $_.ProcessId -notin $owned.ProcessId -and $_.CreationDate -ge $parent.CreationDate }
        })
        if (!$next.Count) { break }
        $owned += $next
    }
    if ($daemonPid -notin $owned.ProcessId) { throw 'Isolated daemon missing from preview sample' }
    foreach ($p in $owned) {
        $role = $p.Name
        if ($role -eq 'msedgewebview2.exe') {
            $role = if ($p.CommandLine -match '--type=([^ \"]+)') { $Matches[1] } else { 'browser' }
        }
        [pscustomobject]@{ id=[int]$p.ProcessId; role=$role; created=$p.CreationDate.ToUniversalTime().Ticks.ToString() }
    }
}

function Measure-LoomPreviewResources {
    . (Join-Path $repoRoot 'scripts\otter-canvas-ui-smoke\TrayIdle.ps1')
    $window = [LoomIdleWindow]::Find($desktopPid,$false)
    if ($window -eq [IntPtr]::Zero) { throw 'Missing fixture window' }
    if ([LoomIdleWindow]::IsIconic($window)) {
        if (![LoomIdleWindow]::PostMessage($window,0x112,[IntPtr]0xf120,[IntPtr]::Zero)) { throw 'Fixture restore failed' }
    }
    Wait-TrayIdleState $window $true $false
    $tree = @(Get-PreviewProcessTree)
    if ('renderer' -notin $tree.role) { throw 'Isolated renderer not running' }
    $listeners = @(netstat.exe -ano -p tcp | ForEach-Object {
        if ($_ -match "^\s*TCP\s+127\.0\.0\.1:$cdpPort\s+0\.0\.0\.0:0\s+\S+\s+(\d+)\s*$") { [int]$Matches[1] }
    })
    if ($listeners.Count -ne 1 -or $listeners[0] -notin @($tree | Where-Object role -eq 'browser' | ForEach-Object id)) {
        throw 'CDP listener does not belong to the isolated WebView browser'
    }
    $freeStart = (Get-CimInstance Win32_OperatingSystem -Property FreePhysicalMemory).FreePhysicalMemory
    $filter = ($tree | ForEach-Object { "IDProcess=$($_.id)" }) -join ' OR '
    $samples = [Collections.Generic.List[object]]::new()
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = (Get-Command node).Source
    $start.WorkingDirectory = $runDir
    $start.Arguments = "`"$inspectorPath`" --debug-port $cdpPort --probe preview-cycles --mode $PreviewResources"
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardError = $true
    $driver = [Diagnostics.Process]::Start($start)
    $errors = $driver.StandardError.ReadToEndAsync()
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    $complete = $false
    try {
        while (!$driver.HasExited) {
            if ($deadline.Elapsed.TotalMinutes -gt 5) { throw 'Preview resource driver timed out' }
            if (![LoomIdleWindow]::IsWindowVisible($window) -or [LoomIdleWindow]::IsIconic($window)) {
                throw 'Fixture hidden/minimized during preview measurement; discard this sample.'
            }
            $rows = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter $filter `
                -Property IDProcess,ElapsedTime,WorkingSetPrivate,PrivateBytes,PercentProcessorTime,Timestamp_Sys100NS |
                ForEach-Object { [pscustomobject]@{
                    id=[int]$_.IDProcess; start=[long]$_.ElapsedTime; cpu=[long]$_.PercentProcessorTime
                    ws=[long]$_.WorkingSetPrivate; commit=[long]$_.PrivateBytes; t=[long]$_.Timestamp_Sys100NS
                } })
            if ($rows.Count -ne $tree.Count) { throw 'A sampled process exited' }
            $samples.Add(@{time=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds(); rows=$rows})
            Start-Sleep -Milliseconds 250
        }
        $driver.WaitForExit()
        if ($driver.ExitCode -ne 0) { throw "Preview resource probe exit $($driver.ExitCode): $(Read-BoundedTaskText $errors 'stderr')" }
        $after = @(Get-PreviewProcessTree)
        if (Compare-Object @($tree | ForEach-Object { "$($_.id):$($_.created)" }) @($after | ForEach-Object { "$($_.id):$($_.created)" })) {
            throw 'Isolated process tree changed; discard this measurement.'
        }
        $complete = $true
    } finally {
        if (!$driver.HasExited) { $driver.Kill(); $driver.WaitForExit() }
        $driver.Dispose()
        Write-JsonFile -Path (Join-Path $runDir 'hd-resources.json') -Value @{
            complete=$complete; cores=[Environment]::ProcessorCount; tree=$tree; samples=$samples.ToArray()
            availableKiBStart=$freeStart; availableKiBEnd=(Get-CimInstance Win32_OperatingSystem -Property FreePhysicalMemory).FreePhysicalMemory
        }
    }
}
