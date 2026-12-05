[CmdletBinding()]
param([Parameter(Mandatory = $true)][scriptblock]$Build)

$ErrorActionPreference = 'Stop'
$owned = [System.Collections.Generic.List[string]]::new()
$mode = 'baseline'
$clock = [Diagnostics.Stopwatch]::StartNew()
$buildClock = $null
try {
    if ($env:LOOM_SCOPED_DEFENDER -eq 'true' -and
        $env:GITHUB_ACTIONS -eq 'true' -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted' -and
        $env:RUNNER_OS -eq 'Windows' -and
        ($env:GITHUB_EVENT_NAME -eq 'workflow_dispatch' -or
            ($env:GITHUB_EVENT_NAME -eq 'push' -and $env:GITHUB_REF -ceq 'refs/heads/main'))) {
        $mode = 'unavailable'
        try {
            $status = Get-MpComputerStatus -ErrorAction Stop
            if ($status.RealTimeProtectionEnabled -and $status.OnAccessProtectionEnabled) {
                $workspace = [IO.Path]::GetFullPath($env:GITHUB_WORKSPACE)
                $repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
                if ($repo -ne (Join-Path $workspace 'Project\Loom') -or $repo -match '[*?%{}\[\]]') {
                    throw 'Unexpected Loom checkout path.'
                }
                $rules = foreach ($relative in @('target\release\deps', 'apps\desktop\src-tauri\target\release\deps')) {
                    $directory = Join-Path $repo $relative
                    for ($check = $directory; $check; $check = Split-Path -Parent $check) {
                        $item = Get-Item -LiteralPath $check -ErrorAction SilentlyContinue
                        if ($item -and (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint))) {
                            throw 'Non-directory or reparse point in compile output path.'
                        }
                    }
                    # Only Rust intermediates, not executables, package outputs, source or caches.
                    foreach ($extension in @('rlib', 'rmeta')) {
                        (Join-Path $directory "*.$extension") + '\:{PathType:file,ScanTrigger:OnAccess}'
                    }
                }
                $existing = @((Get-MpPreference -ErrorAction Stop).ExclusionPath)
                foreach ($rule in $rules) {
                    if ($existing -contains $rule) { continue }
                    # Track before adding, so even a partial write gets cleaned up.
                    $owned.Add($rule)
                    Add-MpPreference -ExclusionPath $rule -ErrorAction Stop
                }
                $actual = @((Get-MpPreference -ErrorAction Stop).ExclusionPath)
                if (@($rules | Where-Object { $actual -notcontains $_ }).Count -ne 0) {
                    throw 'The requested exclusions could not be verified.'
                }
                $mode = 'scoped-configured'
            } else {
                $mode = 'already-inactive'
            }
        } catch {
            Write-Warning 'Scoped Defender optimization unavailable; normal build will run after cleanup.'
        }
    }

    if ($mode -ne 'scoped-configured' -and $owned.Count) {
        foreach ($rule in $owned) {
            if (@((Get-MpPreference -ErrorAction Stop).ExclusionPath) -contains $rule) {
                Remove-MpPreference -ExclusionPath $rule -ErrorAction Stop
            }
        }
        $actual = @((Get-MpPreference -ErrorAction Stop).ExclusionPath)
        if (@($owned | Where-Object { $actual -contains $_ }).Count) {
            throw 'Temporary Defender exclusion cleanup did not verify.'
        }
        $owned.Clear()
    }

    $buildClock = [Diagnostics.Stopwatch]::StartNew()
    & $Build
} finally {
    if ($buildClock) { $buildClock.Stop() }
    foreach ($rule in $owned) {
        if (@((Get-MpPreference -ErrorAction Stop).ExclusionPath) -contains $rule) {
            Remove-MpPreference -ExclusionPath $rule -ErrorAction Stop
        }
    }
    if ($owned.Count) {
        $actual = @((Get-MpPreference -ErrorAction Stop).ExclusionPath)
        if (@($owned | Where-Object { $actual -contains $_ }).Count) {
            throw 'Temporary Defender exclusion cleanup did not verify.'
        }
    }
    $clock.Stop()
    $buildSeconds = if ($buildClock) { $buildClock.Elapsed.TotalSeconds } else { 0 }
    Write-Host ('Loom Windows candidate: Defender mode={0}; build={1:F2}s; step={2:F2}s' -f
        $mode, $buildSeconds, $clock.Elapsed.TotalSeconds)
}
