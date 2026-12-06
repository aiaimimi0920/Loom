$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

function Get-SurfaceActionReferences($Node) {
    if ($Node.PSObject.Properties["events"]) {
        foreach ($binding in $Node.events.PSObject.Properties) {
            [string]$binding.Value
        }
    }
    if ($Node.PSObject.Properties["children"]) {
        foreach ($child in $Node.children) {
            Get-SurfaceActionReferences $child
        }
    }
}

foreach ($name in @("surface-stock-card", "surface-device-dashboard", "surface-project-form")) {
    $package = Join-Path $PSScriptRoot "fixtures\surface-smoke\$name"
    $manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $package "manifest.json") | ConvertFrom-Json
    $runtime = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $package "art.runtime.json") | ConvertFrom-Json
    $scene = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $package "surface\main.json") | ConvertFrom-Json
    $actions = @($manifest.metadata.capabilities.surface.actions)
    if (!$actions.Count) { throw "$name declares no Surface actions" }
    $declared = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($action in $actions) {
        if ([string]::IsNullOrWhiteSpace($action.id) -or !$declared.Add($action.id)) {
            throw "$name has an empty or duplicate Surface action ID: $($action.id)"
        }
        $timeout = [int64]$action.timeoutMs
        if ($timeout -lt 10000 -or $timeout -gt [int64]$runtime.limits.timeoutMs) {
            throw "$name action $($action.id) timeout must cover startup and fit within the runtime limit: $timeout"
        }
    }
    [string[]]$references = @(Get-SurfaceActionReferences $scene.scene)
    if (!$declared.SetEquals($references)) {
        throw "$name Surface scene bindings do not match its declared action IDs"
    }
    foreach ($byte in [IO.File]::ReadAllBytes((Join-Path $package "runtime\main.ps1"))) {
        if ($byte -gt 0x7F) { throw "$name runtime must remain ASCII-safe for Windows PowerShell 5.1" }
    }
}
Write-Host "Optional Surface prototype source contract passed."
