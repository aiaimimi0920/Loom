# Optional native resource probe for the existing fresh desktop, isolated ports and WebView.
# Exercise the tray callback on this fixture's HWND only, not a click on the user's Explorer.
Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class LoomIdleWindow {
    delegate bool Callback(IntPtr window, IntPtr param);
    [DllImport("user32")] static extern bool EnumWindows(Callback callback, IntPtr param);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder value, int size);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder value, int size);
    [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    public static IntPtr Find(int pid, bool tray) {
        var result = IntPtr.Zero;
        EnumWindows((window, unused) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner != pid) return true;
            var value = new StringBuilder(160);
            if (tray) GetClassName(window, value, value.Capacity); else GetWindowText(window, value, value.Capacity);
            if (value.ToString() != (tray ? "tray_icon_app" : "Loom")) return true;
            result = window; return false;
        }, IntPtr.Zero);
        return result;
    }
}
"@

function Get-TrayIdleSnapshot {
    $tree = @(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate)
    $owned = @($tree | Where-Object ProcessId -eq $desktopPid)
    while ($true) {
        $next = @($tree | Where-Object {
            $child = $_
            $child.ProcessId -notin $owned.ProcessId -and $child.ParentProcessId -in $owned.ProcessId -and
                ($owned | Where-Object { $_.ProcessId -eq $child.ParentProcessId -and $_.CreationDate -le $child.CreationDate })
        })
        if (!$next.Count) { break }
        $owned += $next
    }
    if ($owned.ProcessId -notcontains $daemonPid) { throw 'Lost owned daemon process' }
    $procs = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object IDProcess -in $owned.ProcessId)
    $threads = @(Get-CimInstance Win32_PerfRawData_PerfProc_Thread -Filter "IDProcess=$daemonPid")
    $main = (Get-Process -Id $daemonPid).Threads | Sort-Object StartTime,Id | Select-Object -First 1
    $counter = $threads | Where-Object IDThread -eq $main.Id
    if (!$counter) { throw 'Missing daemon main-thread counter' }
    return @{ processes=$procs; main=$counter }
}

function Measure-TrayIdle {
    $before = Get-TrayIdleSnapshot
    Start-Sleep -Seconds 20
    $after = Get-TrayIdleSnapshot
    if ($after.main.IDThread -ne $before.main.IDThread) { throw 'Daemon main thread changed' }
    $perProcess = foreach ($end in $after.processes) {
        $start = @($before.processes | Where-Object { $_.IDProcess -eq $end.IDProcess -and $_.ElapsedTime -eq $end.ElapsedTime })
        if ($start.Count -ne 1) { throw 'Process tree changed during idle measurement' }
        $seconds = ([decimal]$end.Timestamp_Sys100NS - [decimal]$start[0].Timestamp_Sys100NS) / 1e7
        [pscustomobject]@{
            pid=[int]$end.IDProcess; name=($end.Name -replace '#\d+$','')
            privateWSMiB=([double]$end.WorkingSetPrivate / 1MB); privateCommitMiB=([double]$end.PrivateBytes / 1MB)
            cpuMachinePct=(100 * ([decimal]$end.PercentProcessorTime - [decimal]$start[0].PercentProcessorTime) / 1e7 / $seconds / [Environment]::ProcessorCount)
        }
    }
    if ($after.processes.Count -ne $before.processes.Count) { throw 'A sampled process exited' }
    $elapsed = ([decimal]$after.main.Timestamp_Sys100NS - [decimal]$before.main.Timestamp_Sys100NS) / 1e7
    return [ordered]@{
        seconds=[math]::Round($elapsed,2)
        daemonMainSwitchesPerSecond=([math]::Round((([decimal]$after.main.ContextSwitchesPersec - [decimal]$before.main.ContextSwitchesPersec) / $elapsed),2))
        machineCpuPct=($perProcess | Measure-Object cpuMachinePct -Sum).Sum
        privateWSMiB=($perProcess | Measure-Object privateWSMiB -Sum).Sum
        privateCommitMiB=($perProcess | Measure-Object privateCommitMiB -Sum).Sum
        processes=@($perProcess)
    }
}

function Wait-TrayIdleState([IntPtr]$Window, [bool]$Visible, [bool]$VerifyTarget, [bool]$Minimized = $false) {
    $expected = if ($Visible) { '0' } else { '1' }
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        $shown = [LoomIdleWindow]::IsWindowVisible($Window)
        $iconic = [LoomIdleWindow]::IsIconic($Window)
        # A hidden HWND can retain its iconic placement. Only a *shown* HWND
        # distinguishes ordinary minimize from a fully displayed window.
        if ($shown -eq ($Visible -or $Minimized) -and (!$shown -or $iconic -eq $Minimized)) {
            if (!$VerifyTarget) { return }
            $observed = Get-Content -LiteralPath $stderrPath -Encoding utf8 -ErrorAction Stop |
                Where-Object { $_ -match '^loom-webview-memory-target=-?\d+$' } | Select-Object -Last 1
            if ($observed -eq "loom-webview-memory-target=$expected") { return }
        }
        Start-Sleep -Milliseconds 100
    } while ($deadline.Elapsed.TotalSeconds -lt 8)
    throw "Main window did not reach displayed=$Visible minimized=$Minimized with WebView2 target=$expected (shown=$shown iconic=$iconic)"
}

function Get-TrayDocumentState {
    $state = & node $inspectorPath --debug-port $cdpPort --probe display
    if ($LASTEXITCODE -ne 0 -or $state -notin @('visible','hidden')) { throw 'Could not read the fixture WebView display state' }
    return $state
}

function Test-LoomHiddenSettingsSave {
    $main = [LoomIdleWindow]::Find($desktopPid,$false)
    $tray = [LoomIdleWindow]::Find($desktopPid,$true)
    $prior = (Invoke-JsonGet -Uri "$daemonUrl/v1/settings").settings.general.minimize_to_tray
    Assert-Equal $true $prior 'Expected default settings on the isolated daemon.'
    $armed = & node $inspectorPath --debug-port $cdpPort --probe arm-hidden-save
    if ($LASTEXITCODE -ne 0 -or $armed -ne 'armed') { throw 'Failed to arm the isolated settings edit' }
    if (![LoomIdleWindow]::PostMessage($main,0x10,[IntPtr]::Zero,[IntPtr]::Zero)) { throw 'Settings WM_CLOSE failed' }
    Wait-TrayIdleState $main $false $true
    $path = Join-Path $controlPlaneRoot 'settings\settings.json'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $saved = if (Test-Path -LiteralPath $path) {
            ([IO.File]::ReadAllText($path) | ConvertFrom-Json).general.minimize_to_tray
        }
        if ($saved -is [bool] -and !$saved) { break }
        Start-Sleep -Milliseconds 100
    } while ($timer.Elapsed.TotalSeconds -lt 12)
    Assert-True ($saved -is [bool] -and !$saved) 'Background autosave did not reach the isolated settings file.'
    $current = (Invoke-JsonGet -Uri "$daemonUrl/v1/settings").settings.general.minimize_to_tray
    Assert-Equal $false $current 'Daemon settings readback did not match the saved value.'
    Assert-Equal 'hidden' (Get-TrayDocumentState) 'The settings fixture restored prematurely.'
    if (![LoomIdleWindow]::PostMessage($tray,6002,[IntPtr]::Zero,[IntPtr]0x202)) { throw 'Settings restore failed' }
    Wait-TrayIdleState $main $true $true
    Write-JsonFile -Path (Join-Path $runDir 'hidden-settings-save.json') -Value @{
        initialValue=$prior; hiddenFileValue=$saved; hiddenDaemonValue=$current; restored=$true
    }
}

function Test-LoomTrayIdle([bool]$VerifyTarget, [scriptblock]$WhileHidden) {
    $main = [LoomIdleWindow]::Find($desktopPid,$false)
    $tray = [LoomIdleWindow]::Find($desktopPid,$true)
    if ($main -eq [IntPtr]::Zero -or $tray -eq [IntPtr]::Zero -or ![LoomIdleWindow]::IsWindowVisible($main)) {
        throw 'Missing visible fixture main window or owned native tray'
    }
    if ([LoomIdleWindow]::IsIconic($main) -and
        ![LoomIdleWindow]::PostMessage($main,0x112,[IntPtr]0xf120,[IntPtr]::Zero)) { throw 'Initial SC_RESTORE failed' }
    Wait-TrayIdleState $main $true $false
    $initial = Get-TrayDocumentState
    Assert-Equal 'visible' $initial 'Initial WebView must be visible.'
    $result = [ordered]@{ initialDocumentState=$initial; visible=(Measure-TrayIdle) }
    if (![LoomIdleWindow]::IsWindowVisible($main) -or [LoomIdleWindow]::IsIconic($main) -or
        (Get-TrayDocumentState) -ne 'visible') { throw 'Foreground sample ended hidden or minimized; discard it.' }
    if (![LoomIdleWindow]::PostMessage($main,0x10,[IntPtr]::Zero,[IntPtr]::Zero)) { throw 'WM_CLOSE failed' }
    Wait-TrayIdleState $main $false $VerifyTarget
    & $WhileHidden
    $result.hidden = Measure-TrayIdle
    $result.trayDocumentState = Get-TrayDocumentState
    if ($VerifyTarget) { Assert-Equal 'hidden' $result.trayDocumentState 'Tray-hidden WebView kept rendering.' }
    $bridge = Invoke-JsonGet -Uri "$daemonUrl/v1/hook-bridge/status"
    Assert-True ([bool]$bridge.running -and [int]$bridge.subscribedClients -gt 0) 'Hidden desktop lost its bridge subscription'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    # Pinned tray-icon Win32 callback WM_USER_TRAYICON, WM_LBUTTONUP.
    if (![LoomIdleWindow]::PostMessage($tray,6002,[IntPtr]::Zero,[IntPtr]0x202)) { throw 'Tray callback failed' }
    Wait-TrayIdleState $main $true $VerifyTarget
    $result.restoreObservedMs = $timer.ElapsedMilliseconds
    # Ordinary taskbar minimize/restore is distinct from hiding the HWND in the notification area.
    if (![LoomIdleWindow]::PostMessage($main,0x112,[IntPtr]0xf020,[IntPtr]::Zero)) { throw 'SC_MINIMIZE failed' }
    Wait-TrayIdleState $main $false $VerifyTarget $true
    $result.minimizedDocumentState = Get-TrayDocumentState
    if ($VerifyTarget) { Assert-Equal 'hidden' $result.minimizedDocumentState 'Minimized WebView kept rendering.' }
    if (![LoomIdleWindow]::PostMessage($main,0x112,[IntPtr]0xf120,[IntPtr]::Zero)) { throw 'SC_RESTORE failed' }
    Wait-TrayIdleState $main $true $VerifyTarget
    $result.restoredDocumentState = Get-TrayDocumentState
    Assert-Equal 'visible' $result.restoredDocumentState 'Restored WebView did not become visible.'
    $result.ordinaryMinimizeRestored = $true
    $result.checkedMemoryTarget = $VerifyTarget
    Write-JsonFile -Path (Join-Path $runDir 'tray-idle.json') -Value $result
}
