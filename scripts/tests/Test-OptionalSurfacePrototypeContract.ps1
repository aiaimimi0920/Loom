$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot "..\LoomPluginSource.ps1")
$artRoot = Join-Path (Get-LoomPluginSourceRoot) "art"
foreach ($name in @("surface-stock-card", "surface-device-dashboard", "surface-project-form")) {
    $package = Join-Path $artRoot $name
    $manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $package "manifest.json") | ConvertFrom-Json
    $runtime = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $package "art.runtime.json") | ConvertFrom-Json
    $actions = @($manifest.metadata.capabilities.surface.actions)
    if (!$actions.Count) { throw "$name declares no Surface actions" }
    foreach ($action in $actions) {
        $timeout = [int64]$action.timeoutMs
        if ($timeout -lt 10000 -or $timeout -gt [int64]$runtime.limits.timeoutMs) {
            throw "$name action $($action.id) timeout must cover startup and fit within the runtime limit: $timeout"
        }
    }
    foreach ($byte in [IO.File]::ReadAllBytes((Join-Path $package "runtime\main.ps1"))) {
        if ($byte -gt 0x7F) { throw "$name runtime must remain ASCII-safe for Windows PowerShell 5.1" }
    }
}
Write-Host "Optional Surface prototype source contract passed."
