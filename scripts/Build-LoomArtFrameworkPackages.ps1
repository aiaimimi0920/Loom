param(
    [string]$OutputRoot = ".loom-art-store-data\frameworks",
    [ValidateSet("Debug", "Release")]
    [string]$Configuration = "Release",
    [string]$SigningKeyPath = $env:LOOM_PACKAGE_SIGNING_KEY_PATH,
    [string]$SigningPublisherId = $env:LOOM_PACKAGE_SIGNING_PUBLISHER_ID
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

function Write-Utf8NoBomFile {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Content
    )

    [System.IO.File]::WriteAllText($Path, $Content, [System.Text.UTF8Encoding]::new($false))
}

function Write-AsciiFile {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Content
    )

    [System.IO.File]::WriteAllText($Path, $Content, [System.Text.ASCIIEncoding]::new())
}

function Assert-PathInside {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Root,
        [Parameter(Mandatory = $true)][string]$Label
    )

    $resolvedPath = [System.IO.Path]::GetFullPath($Path).TrimEnd('\') + '\'
    $resolvedRoot = [System.IO.Path]::GetFullPath($Root).TrimEnd('\') + '\'
    if (-not $resolvedPath.StartsWith($resolvedRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "$Label escaped its intended root: $Path"
    }
}

$scriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = Split-Path -Parent $scriptRoot
. (Join-Path $scriptRoot "PackageSigning.ps1")
$signingContext = New-LoomPackageSigningContext `
    -RepoRoot $repoRoot `
    -KeyPath $SigningKeyPath `
    -PublisherId $SigningPublisherId
$packagesRoot = Join-Path $repoRoot "framework-packages"
$runtimeHostManifest = Join-Path $packagesRoot "runtime-host\Cargo.toml"
$outputRootPath = if ([System.IO.Path]::IsPathRooted($OutputRoot)) {
    [System.IO.Path]::GetFullPath($OutputRoot)
}
else {
    [System.IO.Path]::GetFullPath((Join-Path $repoRoot $OutputRoot))
}
$stagingRoot = Join-Path $outputRootPath ".staging"
$expectedIds = @(
    "process",
    "cloud_api",
    "mcp",
    "workflow"
)

if (-not (Test-Path -LiteralPath $runtimeHostManifest -PathType Leaf)) {
    throw "External framework runtime host manifest not found: $runtimeHostManifest"
}
New-Item -ItemType Directory -Force -Path $outputRootPath | Out-Null
Assert-PathInside -Path $stagingRoot -Root $outputRootPath -Label "framework staging root"
if (Test-Path -LiteralPath $stagingRoot) {
    Remove-Item -LiteralPath $stagingRoot -Recurse -Force
}
foreach ($existingZip in Get-ChildItem -LiteralPath $outputRootPath -File -Filter "*.zip") {
    Remove-Item -LiteralPath $existingZip.FullName -Force
    $sidecar = "$($existingZip.FullName).sha256"
    if (Test-Path -LiteralPath $sidecar -PathType Leaf) {
        Remove-Item -LiteralPath $sidecar -Force
    }
}
New-Item -ItemType Directory -Force -Path $stagingRoot | Out-Null

if ($env:CARGO_TARGET_DIR -and $env:CARGO_TARGET_DIR -notmatch '^[A-Za-z]:[\\/]') {
    throw 'Framework builds require an absolute local CARGO_TARGET_DIR.'
}
$cargoArguments = @("build", "--locked", "--manifest-path", $runtimeHostManifest)
foreach ($id in $expectedIds) {
    $cargoArguments += @("--bin", "loom-framework-$($id.Replace('_', '-'))")
}
if ($Configuration -eq "Release") {
    $cargoArguments += "--release"
}
& cargo @cargoArguments
if ($LASTEXITCODE -ne 0) {
    throw "Failed to build external framework runtime host."
}

$profile = if ($Configuration -eq "Release") { "release" } else { "debug" }
$hostTarget = if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) } else { Join-Path $packagesRoot 'runtime-host/target' }

$summary = @()
Add-Type -AssemblyName System.IO.Compression.FileSystem
try {
    foreach ($id in $expectedIds) {
        $sourceDir = Join-Path $packagesRoot $id
        $sourceManifestPath = Join-Path $sourceDir "framework.manifest.json"
        if (-not (Test-Path -LiteralPath $sourceManifestPath -PathType Leaf)) {
            throw "Framework manifest not found: $sourceManifestPath"
        }

        $manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath $sourceManifestPath | ConvertFrom-Json
        if ([string]$manifest.id -ne $id) {
            throw "Framework manifest id mismatch: expected $id, got $($manifest.id)"
        }
        if ($null -eq $manifest.publisher -or [string]::IsNullOrWhiteSpace([string]$manifest.publisher.id)) {
            throw "Framework manifest publisher id is required: $id"
        }
        $command = ([string]$manifest.entry.command).Replace('/', '\')
        $exeName = "loom-framework-$($id.Replace('_', '-')).exe"
        if ($command -cne "runtime\$exeName") {
            throw "Framework manifest entry.command must reference its dedicated runtime: $id"
        }
        $hostExecutable = Join-Path $hostTarget "$profile/$exeName"

        $stageDir = Join-Path $stagingRoot $id
        Assert-PathInside -Path $stageDir -Root $stagingRoot -Label "framework package staging directory"
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent (Join-Path $stageDir $command)) | Out-Null
        Copy-Item -LiteralPath $sourceManifestPath -Destination (Join-Path $stageDir "framework.manifest.json") -Force
        Copy-Item -LiteralPath $hostExecutable -Destination (Join-Path $stageDir $command) -Force

        if ($id -eq "process") {
            $pythonEmbedRoot = Join-Path $repoRoot "resources\python-embed"
            if (-not (Test-Path -LiteralPath $pythonEmbedRoot -PathType Container)) {
                throw "Process framework package requires the embedded Python runtime: $pythonEmbedRoot"
            }
            Copy-Item -LiteralPath $pythonEmbedRoot -Destination (Join-Path $stageDir "python-embed") -Recurse -Force
        }

        $stagedManifest = $manifest | ConvertTo-Json -Depth 20 | ConvertFrom-Json
        $stagedArgs = @($stagedManifest.entry.args | ForEach-Object { [string]$_ })
        if ($stagedArgs -notcontains "--framework-id") {
            $stagedManifest.entry.args = @($stagedArgs + @("--framework-id", $id))
        }
        Write-Utf8NoBomFile `
            -Path (Join-Path $stageDir "framework.manifest.json") `
            -Content ($stagedManifest | ConvertTo-Json -Depth 20)
        Invoke-LoomPackageSigning -Context $signingContext -PackageDirectory $stageDir

        $zipPath = Join-Path $outputRootPath "$id.zip"
        if (Test-Path -LiteralPath $zipPath) {
            Remove-Item -LiteralPath $zipPath -Force
        }
        [System.IO.Compression.ZipFile]::CreateFromDirectory($stageDir, $zipPath)
        $hash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        Write-AsciiFile -Path "$zipPath.sha256" -Content "$hash  $id.zip`r`n"
        $summary += [ordered]@{
            id = $id
            version = [string]$stagedManifest.version
            protocolVersion = [string]$stagedManifest.protocolVersion
            manifest = "framework-packages/$id/framework.manifest.json"
            zip = "$id.zip"
            bytes = (Get-Item -LiteralPath $zipPath).Length
            sha256 = $hash
        }
    }
}
finally {
    if (Test-Path -LiteralPath $stagingRoot) {
        Assert-PathInside -Path $stagingRoot -Root $outputRootPath -Label "framework staging cleanup"
        Remove-Item -LiteralPath $stagingRoot -Recurse -Force
    }
}

$summaryPath = Join-Path $outputRootPath "summary.json"
Write-Utf8NoBomFile -Path $summaryPath -Content (([ordered]@{
    configuration = $Configuration
    frameworks = $summary
} | ConvertTo-Json -Depth 20) + "`n")
Write-Host "Built $($summary.Count) independent Art framework packages under $outputRootPath"
