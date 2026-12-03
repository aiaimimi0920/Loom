[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$OutputRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "LoomReleaseLayout.ps1")
$repo = Split-Path -Parent $PSScriptRoot
$destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputRoot)
if (Test-Path -LiteralPath $destination) { throw "Stock plugin output must be a new directory: $destination" }
$parent = Split-Path -Parent $destination
New-Item -ItemType Directory -Force -Path $parent | Out-Null
$work = Join-Path $repo (".tmp\stock-plugin-" + [guid]::NewGuid().ToString("N"))
Assert-LoomPathHasNoReparsePoints -RootPath $repo -Path $work
$mcp = Join-Path $work "mcp-servers"
$arts = Join-Path $work "arts"
New-Item -ItemType Directory -Path $work -Force | Out-Null
try {
    & (Join-Path $PSScriptRoot "Build-LoomMcpServerPackages.ps1") -OutputRoot $mcp -Selection Stock
    & (Join-Path $PSScriptRoot "Build-LoomSampleArtPackages.ps1") -OutputRoot $arts -Selection Stock
    & (Join-Path $PSScriptRoot "tests\Test-LoomMcpServerPackageContract.ps1") -ArtifactRoot $mcp -Selection Stock
    & (Join-Path $PSScriptRoot "tests\Test-LoomStockMonitorArt.ps1") -ArtifactRoot $arts

    $files = @(
        (Join-Path $mcp "stock-api.zip"), (Join-Path $arts "custom-stock-monitor.zip")
    )
    foreach ($zip in $files) {
        $name = [IO.Path]::GetFileName($zip)
        $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
        if ([IO.File]::ReadAllText("$zip.sha256").TrimEnd("`r", "`n") -cne "$hash  $name") {
            throw "Stock plugin checksum mismatch: $name"
        }
    }
    # Create the public directory only after both package contracts pass; never overwrite existing files.
    New-Item -ItemType Directory -Path $destination | Out-Null
    foreach ($zip in $files) {
        foreach ($file in @($zip, "$zip.sha256")) {
            [IO.File]::Copy($file, (Join-Path $destination ([IO.Path]::GetFileName($file))), $false)
        }
    }
} finally {
    Assert-LoomPathHasNoReparsePoints -RootPath $repo -Path $work
    $null = Get-LoomSafeDescendantFiles -RootPath $work
    Remove-Item -LiteralPath $work -Recurse -Force
}
Write-Host "Built optional Stock API MCP and Stock Monitor Art downloads under $destination"
