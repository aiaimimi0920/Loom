[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$PackageDir,
    [switch]$RunSmoke,
    [switch]$RunOptionalPluginSmoke,
    [string]$FrameworkArtifactRoot = "",
    [switch]$RequireCleanSource,
    [switch]$VerifyCiStaging,
    [string]$NativeBridgeProbeExecutable = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
if ($RunOptionalPluginSmoke -and -not $RunSmoke) {
    throw "-RunOptionalPluginSmoke requires -RunSmoke."
}

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
$layoutPath = Join-Path $repoRoot "scripts\LoomReleaseLayout.ps1"
. $layoutPath
. (Join-Path $PSScriptRoot "ExtensionCompatibility.ps1")

$moduleRoot = Join-Path $PSScriptRoot "verify-release"
. (Join-Path $moduleRoot "Common.ps1")
. (Join-Path $moduleRoot "DesktopPayload.ps1")
. (Join-Path $moduleRoot "CliSdkPayload.ps1")
. (Join-Path $moduleRoot "SupplyChain.ps1")

$packageFullPath = [System.IO.Path]::GetFullPath($PackageDir)
Assert-True -Condition (Test-Path -LiteralPath $packageFullPath -PathType Container) -Message "Package directory is missing: $packageFullPath"
$layout = Get-LoomReleaseLayout -PackageDir $packageFullPath

$forbiddenOptionalPayloadPrefixes = @(
    "packages/frameworks/",
    "packages/arts/",
    "packages/mcp-servers/",
    "packages/capabilities/",
    "framework-packages/",
    "art-packages/",
    "mcp-packages/",
    "capability-packages/",
    "resources/script-arts/",
    "resources/workflow-arts/",
    "framework-runtimes/",
    "runtime/python/Arts/",
    "runtime/resources/ocr/"
)
$packageFiles = Get-LoomSafeDescendantFiles -RootPath $packageFullPath | ForEach-Object {
    $_.FullName.Substring($packageFullPath.Length).TrimStart('\', '/').Replace('\', '/')
}
foreach ($relativePath in $packageFiles) {
    Assert-True -Condition ($relativePath -ine "packages/official-art-certifications.json") -Message "Default Loom release must not contain optional plugin metadata: $relativePath"
    foreach ($forbiddenPrefix in $forbiddenOptionalPayloadPrefixes) {
        Assert-True -Condition (-not $relativePath.StartsWith($forbiddenPrefix, [System.StringComparison]::OrdinalIgnoreCase)) -Message "Default Loom release must not contain optional plugin payload: $relativePath"
    }
}

$manifestPath = Join-Path $packageFullPath "manifest.json"
Assert-True -Condition (Test-Path -LiteralPath $manifestPath -PathType Leaf) -Message "Missing manifest.json."
$manifest = $layout.manifest
if ($VerifyCiStaging) {
    Assert-True -Condition ($RequireCleanSource -and [string]$manifest.versionId -cmatch '^ci-[0-9]+-[0-9a-f]{8}$') `
        -Message '-VerifyCiStaging requires a clean desktop CI staging build (ci-<run>-<sha8>).'
}
foreach ($field in @("frameworkPackages", "frameworkCatalog", "frameworkPackageCatalog", "mcpServerPackages", "mcpServerCatalog", "sampleArtPackages", "sampleArtCatalog")) {
    Assert-True -Condition ($null -eq $manifest.PSObject.Properties[$field]) -Message "Default Loom release must not declare optional plugin catalog field: $field"
}
Assert-True -Condition ([int]$manifest.schemaVersion -in @(1, 2)) -Message "Manifest schema version mismatch."
Assert-Equal -Expected "Loom" -Actual ([string]$manifest.app) -Message "Manifest app mismatch."
Assert-Equal -Expected "Loom" -Actual ([string]$manifest.sourceProject) -Message "Manifest source project mismatch."
Assert-Equal -Expected "windows-x64" -Actual ([string]$manifest.target) -Message "Manifest target mismatch."
Assert-Equal -Expected "." -Actual (@($manifest.sourcePaths) -join ",") -Message "Manifest source paths must be standalone-relative."
Assert-True -Condition (-not ([string]$manifest.repoRoot).Contains("Neuro")) -Message "Manifest must not contain parent repository paths."
Assert-True -Condition (-not ([string]$manifest.destination).Contains(":")) -Message "Manifest destination must not contain an absolute local path."
if ($RequireCleanSource) {
    Assert-True -Condition ([string]$manifest.versionId -notmatch '^internal-') -Message 'Internal candidates cannot pass formal release verification.'
    if ($manifest.PSObject.Properties.Name -contains 'formalReleaseApproved') {
        Assert-Equal -Expected $true -Actual ([bool]$manifest.formalReleaseApproved) -Message 'Formal release approval is required.'
    }
    Assert-Equal -Expected $false -Actual ([bool]$manifest.gitDirty) -Message "Formal release manifest must record gitDirty=false."
    Assert-Equal -Expected $false -Actual ([bool]$manifest.sourceGitDirty) -Message "Formal release source must record sourceGitDirty=false."
}

$exeRecords = @(Get-ManifestRecord -Manifest $manifest -Name "exes")
$expectedExeNames = @("Loom.exe", "loom-daemon.exe")
Assert-Equal -Expected ($expectedExeNames -join ",") -Actual (@($exeRecords | ForEach-Object { [string]$_.name }) -join ",") -Message "Manifest executable set mismatch."
$expectedExePaths = @("Loom.exe", "runtime\loom-daemon.exe")
$actualExePaths = @($exeRecords | ForEach-Object { ([string]$_.path).Replace("/", "\") })
Assert-Equal -Expected ($expectedExePaths -join ",") -Actual ($actualExePaths -join ",") -Message "Manifest executable layout mismatch."
Assert-True -Condition (@($exeRecords | Where-Object { [string]$_.path -in @("loom-desktop.exe", "loom-daemon.exe") }).Count -eq 0) -Message "Desktop package must not expose root-level daemon or legacy desktop executables."
$payloadPaths = @()
foreach ($record in $exeRecords) {
    $payloadPaths += Assert-FileRecord -PackagePath $packageFullPath -Record $record
}

$supportRecords = @(Get-ManifestRecord -Manifest $manifest -Name "supportFiles")
$allowedSupportPaths = @("extension-compatibility.json") + @(
    "loom_aria2.dll", "COPYING", "build-receipt.json", "libaria2-runtime.json", "COPYING.COMBINED", "SOURCE-DELIVERY.md" |
        ForEach-Object { "runtime/download-engine/$_" }
)
foreach ($record in $supportRecords) {
    Assert-True -Condition (([string]$record.path).Replace("\", "/") -cin $allowedSupportPaths) -Message "Unexpected desktop support file: $($record.path)"
    $payloadPaths += Assert-FileRecord -PackagePath $packageFullPath -Record $record
}
if ($RequireCleanSource -and [string]$manifest.versionId -cmatch '^V\d+\.\d+\.\d+$') {
    foreach ($notice in @('COPYING.COMBINED', 'SOURCE-DELIVERY.md')) {
        $relative = "runtime/download-engine/$notice"
        $matchingNotice = @($supportRecords | Where-Object { ([string]$_.path).Replace('\', '/') -ceq $relative })
        Assert-True -Condition ($matchingNotice.Count -eq 1) -Message "Tagged Loom release is missing $relative."
    }
}
$extensionCompatibilityRecords = @($supportRecords | Where-Object {
    ([string]$_.path).Replace("\", "/") -ceq "extension-compatibility.json"
})
$declaredExtensionCompatibility = if ($null -ne $manifest.PSObject.Properties["extensionCompatibility"]) {
    $manifest.extensionCompatibility
} else { $null }
if ($null -ne $declaredExtensionCompatibility) {
    Assert-Equal -Expected 1 -Actual $extensionCompatibilityRecords.Count -Message "Manifest must contain one extension compatibility support record."
    Assert-Equal -Expected ([string]$declaredExtensionCompatibility.sha256) -Actual ([string]$extensionCompatibilityRecords[0].sha256) -Message "Extension compatibility manifest record mismatch."
    $extensionCompatibilityPath = Resolve-PackageRelativePath -BasePath $packageFullPath -RelativePath ([string]$extensionCompatibilityRecords[0].path)
    $extensionCompatibility = Read-LoomExtensionCompatibility -Path $extensionCompatibilityPath
    Assert-LoomExtensionCompatibility -Document $extensionCompatibility -GitHead ([string]$manifest.gitHead) -ExecutableRecords $exeRecords
} else {
    Assert-Equal -Expected 0 -Actual $extensionCompatibilityRecords.Count -Message "Undeclared extension compatibility evidence is forbidden."
}

$buildInfo = @(Get-ManifestRecord -Manifest $manifest -Name "buildInfo")
Assert-Equal -Expected 1 -Actual $buildInfo.Count -Message "Manifest must contain one BUILD_INFO record."
[void](Assert-FileRecord -PackagePath $packageFullPath -Record $buildInfo[0])

$commands = @(Get-ManifestRecord -Manifest $manifest -Name "commands")
Assert-True -Condition ($commands.Count -ge 2) -Message "Manifest must retain build command provenance."
$artifactRecords = @(Get-ManifestRecord -Manifest $manifest -Name "artifacts")
foreach ($artifact in $artifactRecords) {
    Assert-True -Condition ([string]$artifact.kind -notmatch '^(framework|sample-art|mcp-server)-package-') -Message "Default Loom release must not declare optional plugin artifact: $($artifact.kind)"
    [void](Assert-FileRecord -PackagePath $packageFullPath -Record $artifact)
}
$desktopZipRecord = @($artifactRecords | Where-Object { Test-LoomArtifactKind -Artifact $_ -Kind "desktop-zip" })
if (-not $VerifyCiStaging) {
    Assert-Equal -Expected 1 -Actual $desktopZipRecord.Count -Message "Manifest must contain exactly one desktop payload ZIP."
}
$cliZipRecord = @($artifactRecords | Where-Object { Test-LoomArtifactKind -Artifact $_ -Kind "cli-zip" })
Assert-Equal -Expected 1 -Actual $cliZipRecord.Count -Message "Manifest must contain exactly one CLI ZIP."
$desktopSidecarRecord = @($artifactRecords | Where-Object { Test-LoomArtifactKind -Artifact $_ -Kind "zip-sha256" })
if (-not $VerifyCiStaging) {
    Assert-Equal -Expected 1 -Actual $desktopSidecarRecord.Count -Message "Manifest must contain exactly one desktop ZIP checksum sidecar."
}
$cliSidecarRecord = @($artifactRecords | Where-Object { Test-LoomArtifactKind -Artifact $_ -Kind "cli-zip-sha256" })
Assert-Equal -Expected 1 -Actual $cliSidecarRecord.Count -Message "Manifest must contain exactly one CLI ZIP checksum sidecar."
$pluginSdkZipRecord = @($artifactRecords | Where-Object { Test-LoomArtifactKind -Artifact $_ -Kind "plugin-sdk-zip" })
Assert-Equal -Expected 1 -Actual $pluginSdkZipRecord.Count -Message "Manifest must contain exactly one plugin SDK ZIP."
$pluginSdkSidecarRecord = @($artifactRecords | Where-Object { Test-LoomArtifactKind -Artifact $_ -Kind "plugin-sdk-zip-sha256" })
Assert-Equal -Expected 1 -Actual $pluginSdkSidecarRecord.Count -Message "Manifest must contain exactly one plugin SDK ZIP checksum sidecar."
$expectedDesktopZipName = "Loom-$($manifest.versionId)-windows-x64.zip"
$expectedCliZipName = "Loom-CLI-$($manifest.versionId)-windows-x64.zip"
$expectedPluginSdkZipName = "Loom-Plugin-SDK-$($manifest.versionId)-windows-x64.zip"
if ($VerifyCiStaging) {
    Assert-True -Condition ($desktopZipRecord.Count -eq 0 -and $desktopSidecarRecord.Count -eq 0 -and
        $packageFiles -inotcontains "packages/$expectedDesktopZipName" -and
        $packageFiles -inotcontains "packages/$expectedDesktopZipName.sha256") `
        -Message 'CI staging must not contain a desktop ZIP or its sidecar.'
} else {
    Assert-Equal -Expected $expectedDesktopZipName -Actual ([string]$desktopZipRecord[0].name) -Message "Desktop ZIP name does not match the manifest version."
}
Assert-Equal -Expected $expectedCliZipName -Actual ([string]$cliZipRecord[0].name) -Message "CLI ZIP name does not match the manifest version."
Assert-Equal -Expected $expectedPluginSdkZipName -Actual ([string]$pluginSdkZipRecord[0].name) -Message "Plugin SDK ZIP name does not match the manifest version."
if (-not $VerifyCiStaging) {
    Assert-Equal -Expected "packages\$expectedDesktopZipName" -Actual (([string]$desktopZipRecord[0].path).Replace("/", "\")) -Message "Desktop ZIP path does not match its name."
}
Assert-Equal -Expected "packages\$expectedCliZipName" -Actual (([string]$cliZipRecord[0].path).Replace("/", "\")) -Message "CLI ZIP path does not match its name."
Assert-Equal -Expected "packages\$expectedPluginSdkZipName" -Actual (([string]$pluginSdkZipRecord[0].path).Replace("/", "\")) -Message "Plugin SDK ZIP path does not match its name."
if (-not $VerifyCiStaging) {
    Assert-ZipChecksumSidecar -PackagePath $packageFullPath -ZipRecord $desktopZipRecord[0] -SidecarRecord $desktopSidecarRecord[0]
}
Assert-ZipChecksumSidecar -PackagePath $packageFullPath -ZipRecord $cliZipRecord[0] -SidecarRecord $cliSidecarRecord[0]
Assert-ZipChecksumSidecar -PackagePath $packageFullPath -ZipRecord $pluginSdkZipRecord[0] -SidecarRecord $pluginSdkSidecarRecord[0]

$checksumEntries = Get-ChecksumEntries -PackagePath $packageFullPath
Assert-Checksums -PackagePath $packageFullPath -Entries $checksumEntries
if (-not $VerifyCiStaging) {
    Assert-ZipPayload -PackagePath $packageFullPath -Manifest $manifest -ExpectedPayloadPaths $payloadPaths
}
Assert-CliZipPayload -PackagePath $packageFullPath -Manifest $manifest
Assert-PluginSdkZipPayload -PackagePath $packageFullPath -Manifest $manifest
Assert-SupplyChainMetadata -PackagePath $packageFullPath -Manifest $manifest
if ($extensionCompatibilityRecords.Count -eq 1) {
    $provenance = Read-LoomVerifiedJsonFile -Path (Join-Path $packageFullPath "provenance\build-provenance.json") -MaxBytes 4MB
    $compatibilitySubjects = @($provenance.subjects | Where-Object { [string]$_.name -ceq "extension-compatibility.json" })
    Assert-Equal -Expected 1 -Actual $compatibilitySubjects.Count -Message "Loom provenance must cover extension compatibility evidence."
    Assert-Equal -Expected ([string]$extensionCompatibilityRecords[0].sha256) -Actual ([string]$compatibilitySubjects[0].sha256) -Message "Loom compatibility provenance hash mismatch."
}

$smokeStatus = "not-run"
$otterCanvasSmokeStatus = "not-run"
$otterErrorPreviewSmokeStatus = "not-run"
$frameworkArtStoreOtterSmokeStatus = "not-run"
$pluginBoundarySmokeStatus = "not-run"
$surfacePrototypeSmokeStatus = "not-run"
$authoredArtCreationSmokeStatus = "not-run"
if ($RunSmoke) {
    $smokePath = Join-Path $repoRoot "scripts\smoke-release.ps1"
    Assert-True -Condition (Test-Path -LiteralPath $smokePath -PathType Leaf) -Message "Missing standalone smoke script: $smokePath"
    $evidenceRoot = Join-Path $repoRoot "target\runtime-smoke"
    $smokeResult = Invoke-CapturedPowerShell -Arguments @(
        "-NoProfile",
        "-ExecutionPolicy", "Bypass",
        "-File", $smokePath,
        "-PackageDir", $packageFullPath,
        "-EvidenceRoot", $evidenceRoot
    )
    $smokeOutput = @($smokeResult.output)
    if ([int]$smokeResult.exitCode -ne 0) {
        throw "Standalone release smoke failed: $($smokeOutput -join [Environment]::NewLine)"
    }
    $smokeStatus = "passed"

    $otterCanvasSmokePath = Join-Path $repoRoot "scripts\Invoke-LoomOtterCanvasUiSmoke.ps1"
    Assert-True -Condition (Test-Path -LiteralPath $otterCanvasSmokePath -PathType Leaf) -Message "Missing Otter canvas UI smoke script: $otterCanvasSmokePath"
    $otterCanvasEvidenceRoot = Join-Path $repoRoot "target\runtime-smoke\otter-canvas"
    $otterCanvasSmokeResult = Invoke-CapturedPowerShell -Arguments @(
        "-NoProfile",
        "-ExecutionPolicy", "Bypass",
        "-File", $otterCanvasSmokePath,
        "-PackageDir", $packageFullPath,
        "-EvidenceRoot", $otterCanvasEvidenceRoot
    )
    $otterCanvasSmokeOutput = @($otterCanvasSmokeResult.output)
    if ([int]$otterCanvasSmokeResult.exitCode -ne 0) {
        throw "Otter canvas UI smoke failed: $($otterCanvasSmokeOutput -join [Environment]::NewLine)"
    }
    $otterCanvasSmokeStatus = "passed"

    $otterErrorPreviewSmokePath = Join-Path $repoRoot "scripts\Invoke-LoomOtterErrorPreviewSmoke.ps1"
    Assert-True -Condition (Test-Path -LiteralPath $otterErrorPreviewSmokePath -PathType Leaf) -Message "Missing Otter error preview smoke script: $otterErrorPreviewSmokePath"
    $otterErrorPreviewEvidenceRoot = Join-Path $repoRoot "target\runtime-smoke\otter-error-preview"
    $otterErrorPreviewSmokeResult = Invoke-CapturedPowerShell -Arguments @(
        "-NoProfile",
        "-ExecutionPolicy", "Bypass",
        "-File", $otterErrorPreviewSmokePath,
        "-PackageDir", $packageFullPath,
        "-EvidenceRoot", $otterErrorPreviewEvidenceRoot
    )
    $otterErrorPreviewSmokeOutput = @($otterErrorPreviewSmokeResult.output)
    if ([int]$otterErrorPreviewSmokeResult.exitCode -ne 0) {
        throw "Otter error preview smoke failed: $($otterErrorPreviewSmokeOutput -join [Environment]::NewLine)"
    }
    $otterErrorPreviewSmokeStatus = "passed"
}

if ($RunOptionalPluginSmoke) {
    if (-not $FrameworkArtifactRoot) {
        $FrameworkArtifactRoot = Join-Path $repoRoot "target\runtime-smoke\framework-artifacts-$([Guid]::NewGuid().ToString('N'))"
        & (Join-Path $repoRoot "scripts\Build-LoomArtFrameworkPackages.ps1") -OutputRoot $FrameworkArtifactRoot
    }
    $FrameworkArtifactRoot = (Resolve-Path -LiteralPath $FrameworkArtifactRoot -ErrorAction Stop).ProviderPath
    $frameworkArtStoreOtterSmokePath = Join-Path $repoRoot "scripts\Invoke-LoomFrameworkArtStoreOtterSmoke.ps1"
    Assert-True -Condition (Test-Path -LiteralPath $frameworkArtStoreOtterSmokePath -PathType Leaf) -Message "Missing framework art-store Otter smoke script: $frameworkArtStoreOtterSmokePath"
    $frameworkArtStoreEvidenceRoot = Join-Path $repoRoot "target\runtime-smoke\framework-art-store-hook"
    $frameworkSmokeArguments = @(
        "-NoProfile",
        "-ExecutionPolicy", "Bypass",
        "-File", $frameworkArtStoreOtterSmokePath,
        "-PackageDir", $packageFullPath,
        "-FrameworkArtifactRoot", $FrameworkArtifactRoot,
        "-Configuration", "Release",
        "-EvidenceRoot", $frameworkArtStoreEvidenceRoot
    )
    if ($NativeBridgeProbeExecutable) {
        $frameworkSmokeArguments += @("-NativeBridgeProbeExecutable", $NativeBridgeProbeExecutable)
    }
    $frameworkArtStoreOtterSmokeResult = Invoke-CapturedPowerShell -Arguments $frameworkSmokeArguments
    $frameworkArtStoreOtterSmokeOutput = @($frameworkArtStoreOtterSmokeResult.output)
    if ([int]$frameworkArtStoreOtterSmokeResult.exitCode -ne 0) {
        throw "Framework art-store Otter smoke failed: $($frameworkArtStoreOtterSmokeOutput -join [Environment]::NewLine)"
    }
    $frameworkArtStoreOtterSmokeStatus = "passed"
}

if ($RunSmoke) {
    $pluginBoundarySmokePath = Join-Path $repoRoot "scripts\Invoke-LoomPluginBoundarySmoke.ps1"
    Assert-True -Condition (Test-Path -LiteralPath $pluginBoundarySmokePath -PathType Leaf) -Message "Missing plugin boundary smoke script: $pluginBoundarySmokePath"
    $pluginBoundaryEvidenceRoot = Join-Path $repoRoot "target\runtime-smoke\plugin-boundary"
    $probeArguments = @(
        "-NoProfile",
        "-ExecutionPolicy", "Bypass",
        "-File", $pluginBoundarySmokePath,
        "-DaemonExecutable", (Join-Path $packageFullPath "runtime\loom-daemon.exe"),
        "-EvidenceRoot", $pluginBoundaryEvidenceRoot
    )
    if ($NativeBridgeProbeExecutable) {
        $probeArguments += @("-NativeBridgeProbeExecutable", $NativeBridgeProbeExecutable)
    }
    $pluginBoundarySmokeResult = Invoke-CapturedPowerShell -Arguments $probeArguments
    $pluginBoundarySmokeOutput = @($pluginBoundarySmokeResult.output)
    if ([int]$pluginBoundarySmokeResult.exitCode -ne 0) {
        throw "Plugin Art boundary smoke failed: $($pluginBoundarySmokeOutput -join [Environment]::NewLine)"
    }
    $pluginBoundarySmokeStatus = "passed"
}

if ($RunOptionalPluginSmoke) {
    & (Join-Path $repoRoot "scripts\tests\Test-OptionalSurfacePrototypeContract.ps1")
    $surfacePrototypeSmokePath = Join-Path $repoRoot "scripts\Invoke-LoomSurfacePrototypeSmoke.ps1"
    Assert-True -Condition (Test-Path -LiteralPath $surfacePrototypeSmokePath -PathType Leaf) -Message "Missing Surface prototype smoke script: $surfacePrototypeSmokePath"
    $surfacePrototypeEvidenceRoot = Join-Path $repoRoot "target\runtime-smoke\surface-prototypes"
    $surfacePrototypeSmokeResult = Invoke-CapturedPowerShell -Arguments @(
        "-NoProfile",
        "-ExecutionPolicy", "Bypass",
        "-File", $surfacePrototypeSmokePath,
        "-PackageDir", $packageFullPath,
        "-FrameworkArtifactRoot", $FrameworkArtifactRoot,
        "-Configuration", "Release",
        "-EvidenceRoot", $surfacePrototypeEvidenceRoot
    )
    $surfacePrototypeSmokeOutput = @($surfacePrototypeSmokeResult.output)
    if ([int]$surfacePrototypeSmokeResult.exitCode -ne 0) {
        throw "Surface prototype smoke failed: $($surfacePrototypeSmokeOutput -join [Environment]::NewLine)"
    }
    $surfacePrototypeSmokeStatus = "passed"
}

if ($RunOptionalPluginSmoke) {
    $authoredArtCreationSmokePath = Join-Path $repoRoot "scripts\tests\Test-LoomAuthoredArtCreateExecution.ps1"
    Assert-True -Condition (Test-Path -LiteralPath $authoredArtCreationSmokePath -PathType Leaf) -Message "Missing authored Art creation smoke script: $authoredArtCreationSmokePath"
    $authoredArtCreationSmokeResult = Invoke-CapturedPowerShell -Arguments @(
        "-NoProfile",
        "-ExecutionPolicy", "Bypass",
        "-File", $authoredArtCreationSmokePath,
        "-DaemonExecutable", (Join-Path $packageFullPath "runtime\loom-daemon.exe"),
        "-FrameworkArtifactRoot", $FrameworkArtifactRoot
    )
    $authoredArtCreationSmokeOutput = @($authoredArtCreationSmokeResult.output)
    if ([int]$authoredArtCreationSmokeResult.exitCode -ne 0) {
        throw "Authored Art creation smoke failed: $($authoredArtCreationSmokeOutput -join [Environment]::NewLine)"
    }
    $authoredArtCreationSmokeStatus = "passed"
}

$result = [ordered]@{
    schemaVersion = 1
    mode = "verify"
    app = "Loom"
    packageDir = $packageFullPath
    manifest = $manifestPath
    filesChecked = @($checksumEntries.Keys).Count
    desktopZipVerified = -not $VerifyCiStaging
    smoke = $smokeStatus
    otterCanvasSmoke = $otterCanvasSmokeStatus
    otterErrorPreviewSmoke = $otterErrorPreviewSmokeStatus
    frameworkArtStoreOtterSmoke = $frameworkArtStoreOtterSmokeStatus
    pluginBoundarySmoke = $pluginBoundarySmokeStatus
    surfacePrototypeSmoke = $surfacePrototypeSmokeStatus
    authoredArtCreationSmoke = $authoredArtCreationSmokeStatus
}
Write-Output ($result | ConvertTo-Json -Depth 10)
