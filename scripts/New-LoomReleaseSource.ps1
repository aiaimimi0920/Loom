[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^V\d+\.\d+\.\d+$')][string]$Tag,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$LoomCommit,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$NeuroCommit,
    [Parameter(Mandatory)][string]$NeuroRoot,
    [Parameter(Mandatory)][string]$NativeRoot,
    [Parameter(Mandatory)][string]$PackageDir,
    [Parameter(Mandatory)][string]$OutputRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$NeuroRoot = [IO.Path]::GetFullPath($NeuroRoot)
$NativeRoot = [IO.Path]::GetFullPath($NativeRoot)
$PackageDir = [IO.Path]::GetFullPath($PackageDir)
$OutputRoot = [IO.Path]::GetFullPath($OutputRoot)
$stage = "$OutputRoot.source"
. (Join-Path $PSScriptRoot 'LoomReleaseLayout.ps1')

function Read-Json([string]$Path) { Get-Content -Raw -Encoding UTF8 -LiteralPath $Path | ConvertFrom-Json }
function Write-Utf8([string]$Path, [string]$Value) {
    [IO.File]::WriteAllText($Path, $Value, [Text.UTF8Encoding]::new($false))
}
function Get-Digest([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
function Get-Subject([string]$Path) {
    $item = Get-Item -LiteralPath $Path
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Release subject is not a regular file: $Path"
    }
    [ordered]@{ name = $item.Name; sha256 = Get-Digest $Path; bytes = $item.Length }
}
function Assert-CleanCheckout([string]$Root, [string]$Commit) {
    $head = & git -C $Root rev-parse HEAD
    if ($LASTEXITCODE -ne 0 -or $head -cne $Commit) { throw "Release source commit mismatch: $Root" }
    $dirty = @(& git -C $Root status --porcelain --untracked-files=normal)
    if ($LASTEXITCODE -ne 0 -or $dirty.Count) { throw "Release source checkout is not clean: $Root" }
    $special = & git -C $Root ls-tree -r $Commit | Where-Object { $_ -match '^(120000|160000) ' }
    if ($LASTEXITCODE -ne 0 -or $special) { throw "Release source checkout contains a link or submodule: $Root" }
}
function Export-Tree([string]$Root, [string]$Commit, [string]$Relative) {
    $archive = Join-Path $stage ($Relative.Replace('/', '-') + '.tar')
    & git -C $Root archive --format=tar "--prefix=$Relative/" "--output=$archive" $Commit
    if ($LASTEXITCODE -ne 0) { throw "Cannot archive $Relative at $Commit" }
    & tar -xf $archive -C $stage
    if ($LASTEXITCODE -ne 0) { throw "Cannot unpack archived tree: $Relative" }
    # Delete only the single archive just created under our fresh staging root.
    Remove-Item -LiteralPath $archive
}

Assert-CleanCheckout $repo $LoomCommit
Assert-CleanCheckout $NeuroRoot $NeuroCommit
$manifest = Read-Json (Join-Path $PackageDir 'manifest.json')
if ($manifest.versionId -cne $Tag -or $manifest.gitHead -cne $LoomCommit -or
    $manifest.gitDirty -ne $false -or $manifest.sourceGitDirty -ne $false -or
    $manifest.distribution -cne 'release' -or $manifest.libaria2ReleaseApproved -ne $true) {
    throw 'Corresponding source requires a clean, matching Windows release build.'
}
foreach ($directory in @($OutputRoot, $stage)) {
    Assert-LoomPathHasNoReparsePoints -RootPath $repo -Path $directory
    if (Test-Path -LiteralPath $directory) { throw "Release source destination already exists: $directory" }
}

$packages = Join-Path $OutputRoot 'packages'
$sbom = Join-Path $OutputRoot 'sbom'
New-Item -ItemType Directory -Path @($packages, $sbom, $stage) | Out-Null
$names = @("Loom-$Tag-windows-x64.zip", "Loom-Plugin-SDK-$Tag-windows-x64.zip")
$subjects = foreach ($name in $names) {
    $archive = Join-Path $PackageDir "packages/$name"
    $subject = Get-Subject $archive
    $matched = @($manifest.artifacts | Where-Object { $_.name -ceq $name -and $_.sha256 -ceq $subject.sha256 -and $_.bytes -eq $subject.bytes })
    if ($matched.Count -ne 1) { throw "Packaged binary no longer matches release manifest: $name" }
    Copy-Item -LiteralPath @($archive, "$archive.sha256") -Destination $packages
    $subject
}
$sbomPath = Join-Path $PackageDir "sbom/Loom-$Tag.cdx.json"
Copy-Item -LiteralPath $sbomPath -Destination $sbom
$subjects += Get-Subject $sbomPath

Export-Tree $repo $LoomCommit 'Project/Loom'
Export-Tree $NeuroRoot $NeuroCommit 'nas_home/NeuroDesign'
$loomSource = Join-Path $stage 'Project/Loom'
$vendor = Join-Path $stage 'cargo-vendor'
$cargoLockArgs = @('--manifest-path', (Join-Path $loomSource 'Cargo.toml'),
    '--sync', (Join-Path $loomSource 'apps/desktop/src-tauri/Cargo.toml'),
    '--sync', (Join-Path $loomSource 'framework-packages/runtime-host/Cargo.toml'))
$config = & cargo vendor --locked --versioned-dirs @cargoLockArgs $vendor
if ($LASTEXITCODE -ne 0 -or -not $config) { throw 'Cannot vendor the committed Rust dependency sources.' }
$cargoConfig = ($config -join "`n") -replace '(?m)^directory = ".*"$', 'directory = "../../cargo-vendor"'
if (-not $cargoConfig.Contains('directory = "../../cargo-vendor"')) { throw 'Cargo did not emit a vendor source configuration.' }
$cargoConfigDir = Join-Path $loomSource '.cargo'
New-Item -ItemType Directory -Path $cargoConfigDir -Force | Out-Null
$configPath = Join-Path $cargoConfigDir 'config.toml'
if (Test-Path -LiteralPath $configPath) { throw 'Release source export must not overwrite tracked Cargo configuration.' }
Write-Utf8 $configPath ($cargoConfig + "`n")

# Check every committed Rust resolution against only the archive's vendored registry.
Push-Location -LiteralPath $loomSource
try {
    foreach ($workspace in @('Cargo.toml', 'apps/desktop/src-tauri/Cargo.toml', 'framework-packages/runtime-host/Cargo.toml')) {
        & cargo metadata --format-version 1 --offline --locked --filter-platform x86_64-pc-windows-msvc --manifest-path $workspace | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "Offline source verification failed: $workspace" }
    }
} finally {
    Pop-Location
}

& node (Join-Path $repo 'scripts/release-npm-sources.mjs') (Join-Path $loomSource 'apps/desktop/package-lock.json') `
    (Join-Path $loomSource 'security/release-npm-sources.json') (Join-Path $stage 'npm-sources')
if ($LASTEXITCODE -ne 0) { throw 'Cannot verify the corresponding npm runtime source inventory.' }

$engine = Join-Path $stage 'libaria2'
$engineInput = Join-Path $NativeRoot 'aria2-1.37.0.tar.xz'
& (Join-Path $repo 'scripts/New-LoomLibAria2SourceBundle.ps1') -ArchivePath $engineInput -BuildRoot $NativeRoot -OutputRoot $engine
$dll = Get-Subject (Join-Path $PackageDir 'runtime/download-engine/loom_aria2.dll')
if ($dll.sha256 -cne (Read-Json (Join-Path $engine 'source-manifest.json')).librarySha256) {
    throw 'Native engine source is not bound to the packaged DLL.'
}
$toolchainList = Join-Path $loomSource 'native/libaria2/toolchain-sources.json'
$toolchain = Join-Path $engine 'toolchain-sources'
New-Item -ItemType Directory -Path $toolchain | Out-Null
foreach ($record in (Read-Json $toolchainList).files) {
    $inputFile = Join-Path $NativeRoot "toolchain-sources/$($record.name)"
    $subject = Get-Subject $inputFile
    if ($subject.sha256 -cne $record.sha256 -or $subject.bytes -ne $record.bytes) {
        throw "Native build toolchain source mismatch: $($record.name)"
    }
    Copy-Item -LiteralPath $inputFile -Destination $toolchain
}
Copy-Item -LiteralPath (Join-Path $loomSource 'native/libaria2/Dockerfile') -Destination $engine
Copy-Item -LiteralPath $toolchainList -Destination $engine
Copy-Item -LiteralPath (Join-Path $loomSource 'native/libaria2/COPYING.COMBINED') -Destination $stage
Copy-Item -LiteralPath (Join-Path $loomSource 'docs/WINDOWS_CORRESPONDING_SOURCE.md') -Destination (Join-Path $stage 'README.md')

$binding = [ordered]@{
    schemaVersion = 1; tag = $Tag; loomCommit = $LoomCommit; neuroCommit = $NeuroCommit
    nativeLibrary = $dll; subjects = @($subjects)
}
Write-Utf8 (Join-Path $stage 'build-binding.json') (($binding | ConvertTo-Json -Depth 8) + "`n")
$sourceName = "Loom-$Tag-corresponding-source.tar.gz"
$sourcePath = Join-Path $packages $sourceName
& tar -czf $sourcePath -C $stage .
if ($LASTEXITCODE -ne 0) { throw 'Cannot archive verified corresponding source.' }
$sourceSubject = Get-Subject $sourcePath
if ($sourceSubject.bytes -ge 2GB) { throw 'Corresponding source exceeds the release asset size limit.' }
Write-Utf8 "$sourcePath.sha256" ("$($sourceSubject.sha256)  $sourceName`n")
$binding.subjects += $sourceSubject
Write-Utf8 (Join-Path $OutputRoot 'release-inputs.json') (($binding | ConvertTo-Json -Depth 8) + "`n")
Write-Output "Verified release inputs: $OutputRoot"
