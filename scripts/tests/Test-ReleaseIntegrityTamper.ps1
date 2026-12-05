[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "../.."))
$verifyPath = Join-Path $repoRoot "scripts/verify-release.ps1"
$layoutPath = Join-Path $repoRoot "scripts/LoomReleaseLayout.ps1"
$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("loom-release-integrity-" + [Guid]::NewGuid().ToString("N"))
. (Join-Path $PSScriptRoot "ReleaseIntegrityProcess.ps1")

function Assert-True {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) { throw $Message }
}

function Assert-Equal {
    param([object]$Expected, [object]$Actual, [string]$Message)
    if ($Expected -ne $Actual) { throw "$Message Expected=[$Expected] Actual=[$Actual]" }
}

function Write-Utf8NoBom {
    param([string]$Path, [string]$Value)
    $parent = Split-Path -Parent $Path
    New-Item -ItemType Directory -Path $parent -Force | Out-Null
    [System.IO.File]::WriteAllText($Path, $Value, [System.Text.UTF8Encoding]::new($false))
}

function Write-Ascii {
    param([string]$Path, [string]$Value)
    $parent = Split-Path -Parent $Path
    New-Item -ItemType Directory -Path $parent -Force | Out-Null
    [System.IO.File]::WriteAllText($Path, $Value, [System.Text.ASCIIEncoding]::new())
}

function Get-Record {
    param([string]$PackageDir, [string]$Kind, [string]$RelativePath)
    $path = Join-Path $PackageDir $RelativePath
    $file = Get-Item -LiteralPath $path
    return [ordered]@{
        kind = $Kind
        name = $file.Name
        path = $RelativePath.Replace("/", "\")
        bytes = [int64]$file.Length
        sha256 = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    }
}

function Write-FixtureFile {
    param([string]$PackageDir, [string]$RelativePath, [string]$Content)
    Write-Utf8NoBom -Path (Join-Path $PackageDir $RelativePath) -Value $Content
}

function New-FixtureZip {
    param([string]$PackageDir, [string]$RelativeZipPath, [hashtable[]]$Entries)
    $stage = Join-Path $tempRoot ("stage-" + [Guid]::NewGuid().ToString("N"))
    $zipPath = Join-Path $PackageDir $RelativeZipPath
    try {
        New-Item -ItemType Directory -Path $stage -Force | Out-Null
        foreach ($entry in $Entries) {
            Write-FixtureFile -PackageDir $stage -RelativePath ([string]$entry.path) -Content ([string]$entry.content)
        }
        New-Item -ItemType Directory -Path (Split-Path -Parent $zipPath) -Force | Out-Null
        Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zipPath -CompressionLevel Optimal
    }
    finally {
        if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    }
}

function New-TraversalZip {
    param([string]$ZipPath)

    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $stream = [System.IO.File]::Open($ZipPath, [System.IO.FileMode]::Create)
    $archive = [System.IO.Compression.ZipArchive]::new(
        $stream,
        [System.IO.Compression.ZipArchiveMode]::Create,
        $false
    )
    try {
        $directoryEntry = $archive.CreateEntry((".." + "/escape/"))
        $fileEntry = $archive.CreateEntry("loom.exe")
        $writer = [System.IO.StreamWriter]::new($fileEntry.Open())
        try {
            $writer.Write("fixture")
        }
        finally {
            $writer.Dispose()
        }
    }
    finally {
        $archive.Dispose()
        $stream.Dispose()
    }
}

function New-WhitespaceEntryZip {
    param([string]$ZipPath)

    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $stream = [System.IO.File]::Open($ZipPath, [System.IO.FileMode]::Create)
    $archive = [System.IO.Compression.ZipArchive]::new(
        $stream,
        [System.IO.Compression.ZipArchiveMode]::Create,
        $false
    )
    try {
        foreach ($entryName in @("loom.exe", " ")) {
            $entry = $archive.CreateEntry($entryName)
            $writer = [System.IO.StreamWriter]::new($entry.Open())
            try {
                $writer.Write("fixture")
            }
            finally {
                $writer.Dispose()
            }
        }
    }
    finally {
        $archive.Dispose()
        $stream.Dispose()
    }
}

function Write-PackageChecksums {
    param([string]$PackageDir)
    $lines = @()
    foreach ($entry in (Get-ChildItem -LiteralPath $PackageDir -Recurse -File | Sort-Object FullName)) {
        $relative = $entry.FullName.Substring($PackageDir.Length + 1).Replace("/", "\")
        if ($relative -ieq "checksums.sha256") { continue }
        $hash = (Get-FileHash -LiteralPath $entry.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $lines += "$hash  $relative"
    }
    Write-Ascii -Path (Join-Path $PackageDir "checksums.sha256") -Value (($lines -join [Environment]::NewLine) + [Environment]::NewLine)
}

function New-IntegrityFixture {
    param(
        [string]$Name,
        [switch]$CiStaging,
        [switch]$ExtraRootExecutable,
        [switch]$FrameworkInDesktopZip,
        [switch]$ExtraCliEntry,
        [switch]$CliMetadataMismatch,
        [switch]$CliEntryCaseMismatch,
        [switch]$CliKindCaseMismatch,
        [switch]$ArtifactNamingMismatch,
        [switch]$PluginSdkPathMismatch,
        [switch]$PluginSdkReadmeMismatch,
        [switch]$ForwardSlashPaths,
        [ValidateSet("valid", "desktop-wrong", "cli-wrong", "no-newline", "extra-line")]
        [string]$SidecarMode = "valid"
    )

    $packageDir = Join-Path $tempRoot $Name
    New-Item -ItemType Directory -Path $packageDir -Force | Out-Null
    Write-FixtureFile -PackageDir $packageDir -RelativePath "Loom.exe" -Content "desktop-fixture"
    Write-FixtureFile -PackageDir $packageDir -RelativePath "runtime/loom-daemon.exe" -Content "daemon-fixture"
    Write-FixtureFile -PackageDir $packageDir -RelativePath "BUILD_INFO.txt" -Content ("Loom Windows release artifact" + [Environment]::NewLine)
    if ($ExtraRootExecutable) {
        Write-FixtureFile -PackageDir $packageDir -RelativePath "loom-desktop.exe" -Content "stale-desktop-fixture"
    }

    $versionId = if ($CiStaging) { "ci-7-01234567" } else { "integrity-fixture" }
    $desktopZipRelative = "packages/Loom-$versionId-windows-x64.zip"
    $cliZipRelative = "packages/Loom-CLI-$versionId-windows-x64.zip"
    $pluginSdkZipRelative = "packages/Loom-Plugin-SDK-$versionId-windows-x64.zip"
    if ($PluginSdkPathMismatch) {
        $pluginSdkZipRelative = "sdk/Loom-Plugin-SDK-integrity-fixture-windows-x64.zip"
    }
    if ($ArtifactNamingMismatch) {
        $desktopZipRelative = "packages/Loom-wrong-version-windows-x64.zip"
        $cliZipRelative = "packages/Loom-CLI-wrong-version-windows-x64.zip"
    }
    $desktopEntries = @(
        @{ path = "Loom.exe"; content = "desktop-fixture" },
        @{ path = "runtime/loom-daemon.exe"; content = "daemon-fixture" }
    )
    if ($FrameworkInDesktopZip) { $desktopEntries += @{ path = "packages/frameworks/mcp.zip"; content = "stale" } }
    New-FixtureZip -PackageDir $packageDir -RelativeZipPath $desktopZipRelative -Entries $desktopEntries
    $cliEntries = @(@{ path = "loom.exe"; content = "cli-fixture" })
    if ($ExtraCliEntry) { $cliEntries += @{ path = "extra.txt"; content = "unexpected-entry" } }
    New-FixtureZip -PackageDir $packageDir -RelativeZipPath $cliZipRelative -Entries $cliEntries
    $sourceProtocolReadme = [System.IO.File]::ReadAllText(
        (Join-Path $repoRoot "protocol\README.md"),
        [System.Text.UTF8Encoding]::new($false, $true)
    )
    $protocolReadmeContent = if ($PluginSdkReadmeMismatch) {
        "!" + $sourceProtocolReadme.Substring(1)
    }
    else {
        $sourceProtocolReadme
    }
    $pluginSdkEntries = @(
        @{ path = "loom-plugin.exe"; content = "plugin-cli-fixture" },
        @{ path = "protocol/README.md"; content = $protocolReadmeContent },
        @{ path = "protocol/schemas/framework-manifest.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/framework-execute-request.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/framework-execute-response.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/framework-authoring.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/art-runtime.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/capability-package.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/capability-runtime.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/device-session.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/extension.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/otter-message.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/surface-manifest.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/surface-message.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/surface-scene.v1.schema.json"; content = "{}" },
        @{ path = "protocol/schemas/surface-stream.v1.schema.json"; content = "{}" },
        @{ path = "sdk/surface/README.md"; content = "surface sdk" },
        @{ path = "sdk/surface/neuro-surface.d.ts"; content = "export {};" },
        @{ path = "scripts/Invoke-LoomCapabilityPluginConformance.ps1"; content = "conformance" },
        @{ path = "scripts/LoomSmokePorts.ps1"; content = "ports" },
        @{ path = "sdk/capability/README.md"; content = "capability sdk" },
        @{ path = "sdk/capability/Test-Templates.ps1"; content = "templates" },
        @{ path = "sdk/capability/fake_host.py"; content = "fake host" },
        @{ path = "sdk/capability/templates/python/runtime.py"; content = "python" },
        @{ path = "sdk/capability/templates/rust/Cargo.toml"; content = "[package]" },
        @{ path = "sdk/capability/templates/rust/src/main.rs"; content = "fn main() {}" },
        @{ path = "sdk/capability/templates/typescript/runtime.ts"; content = "export {};" },
        @{ path = "docs/plugin-development.md"; content = "development" },
        @{ path = "docs/plugin-security.md"; content = "security" },
        @{ path = "docs/release-provenance.md"; content = "provenance" }
    )
    New-FixtureZip -PackageDir $packageDir -RelativeZipPath $pluginSdkZipRelative -Entries $pluginSdkEntries

    $desktopZipPath = Join-Path $packageDir $desktopZipRelative
    $cliZipPath = Join-Path $packageDir $cliZipRelative
    $pluginSdkZipPath = Join-Path $packageDir $pluginSdkZipRelative
    $desktopZipHash = (Get-FileHash -LiteralPath $desktopZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $cliZipHash = (Get-FileHash -LiteralPath $cliZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $pluginSdkZipHash = (Get-FileHash -LiteralPath $pluginSdkZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $desktopZipName = Split-Path -Leaf $desktopZipPath
    $cliZipName = Split-Path -Leaf $cliZipPath
    $pluginSdkZipName = Split-Path -Leaf $pluginSdkZipPath

    $desktopSidecarLine = "$desktopZipHash  $desktopZipName"
    $cliSidecarLine = "$cliZipHash  $cliZipName"
    if ($SidecarMode -eq "desktop-wrong") { $desktopSidecarLine = ("0" * 64) + "  " + $desktopZipName }
    if ($SidecarMode -eq "cli-wrong") { $cliSidecarLine = ("0" * 64) + "  " + $cliZipName }
    $sidecarSuffix = if ($SidecarMode -eq "no-newline") {
        ""
    }
    elseif ($SidecarMode -eq "extra-line") {
        "`r`nunexpected`r`n"
    }
    else {
        [Environment]::NewLine
    }
    Write-Ascii -Path "$desktopZipPath.sha256" -Value ($desktopSidecarLine + $sidecarSuffix)
    Write-Ascii -Path "$cliZipPath.sha256" -Value ($cliSidecarLine + $sidecarSuffix)
    Write-Ascii -Path "$pluginSdkZipPath.sha256" -Value ("$pluginSdkZipHash  $pluginSdkZipName" + [Environment]::NewLine)

    $cycloneDxFixture = '{"bomFormat":"CycloneDX","specVersion":"1.6","components":[{"name":"libaria2","version":"1.37.0","licenses":[{"license":{"id":"GPL-2.0-or-later"}}]}]}'
    $spdxFixture = '{"spdxVersion":"SPDX-2.3","packages":[{"name":"libaria2","versionInfo":"1.37.0","licenseDeclared":"GPL-2.0-or-later"}]}'
    Write-FixtureFile -PackageDir $packageDir -RelativePath "sbom/Loom-integrity-fixture.cdx.json" -Content $cycloneDxFixture
    Write-FixtureFile -PackageDir $packageDir -RelativePath "sbom/Loom-integrity-fixture.spdx.json" -Content $spdxFixture
    Write-FixtureFile -PackageDir $packageDir -RelativePath "provenance/build-provenance.json" -Content '{"schemaVersion":1,"gitHead":"integrity-fixture","gitDirty":false,"subjects":[]}'

    $desktopRecord = Get-Record -PackageDir $packageDir -Kind "desktop-zip" -RelativePath $desktopZipRelative
    $desktopSidecarRecord = Get-Record -PackageDir $packageDir -Kind "zip-sha256" -RelativePath "$desktopZipRelative.sha256"
    $cliRecord = Get-Record -PackageDir $packageDir -Kind "cli-zip" -RelativePath $cliZipRelative
    $cliSidecarRecord = Get-Record -PackageDir $packageDir -Kind "cli-zip-sha256" -RelativePath "$cliZipRelative.sha256"
    $pluginSdkRecord = Get-Record -PackageDir $packageDir -Kind "plugin-sdk-zip" -RelativePath $pluginSdkZipRelative
    $pluginSdkSidecarRecord = Get-Record -PackageDir $packageDir -Kind "plugin-sdk-zip-sha256" -RelativePath "$pluginSdkZipRelative.sha256"
    if ($CliKindCaseMismatch) { $cliRecord.kind = "CLI-ZIP" }

    $cliArtifact = [ordered]@{
        name = "loom-cli"
        entryName = "loom.exe"
        zipName = $cliZipName
        path = $cliZipRelative.Replace("/", "\")
        bytes = $cliRecord.bytes
        sha256 = $cliRecord.sha256
    }
    if ($CliMetadataMismatch) {
        $cliArtifact.bytes = [int64]$cliArtifact.bytes + 1
        $cliArtifact.sha256 = "a" * 64
    }
    if ($CliEntryCaseMismatch) { $cliArtifact.entryName = "LOOM.EXE" }

    $pluginSdkArtifact = [ordered]@{
        name = "loom-plugin-sdk"
        entryName = "loom-plugin.exe"
        zipName = $pluginSdkZipName
        path = $pluginSdkZipRelative.Replace("/", "\")
        bytes = $pluginSdkRecord.bytes
        sha256 = $pluginSdkRecord.sha256
        protocolVersion = "loom.framework.v1"
        schemaCount = 14
    }

    $manifest = [ordered]@{
        schemaVersion = 2
        app = "Loom"
        sourceProject = "Loom"
        versionId = $versionId
        builtAt = "2026-01-01T00:00:00.0000000Z"
        gitHead = "integrity-fixture"
        gitShortSha = "integrity"
        gitDirty = $false
        profile = "release"
        target = "windows-x64"
        repoRoot = "."
        outputRoot = "."
        destination = "integrity-fixture"
        commands = @(
            [ordered]@{ display = "fixture build"; workingDirectory = "."; logPath = "logs/build.log" },
            [ordered]@{ display = "fixture package"; workingDirectory = "."; logPath = "logs/package.log" }
        )
        exes = @(
            (Get-Record -PackageDir $packageDir -Kind "exe" -RelativePath "Loom.exe"),
            (Get-Record -PackageDir $packageDir -Kind "exe" -RelativePath "runtime/loom-daemon.exe")
        )
        supportFiles = @()
        cliArtifact = $cliArtifact
        pluginSdkArtifact = $pluginSdkArtifact
        buildInfo = (Get-Record -PackageDir $packageDir -Kind "build-info" -RelativePath "BUILD_INFO.txt")
        artifacts = @($desktopRecord, $desktopSidecarRecord, $cliRecord, $cliSidecarRecord, $pluginSdkRecord, $pluginSdkSidecarRecord)
        sbom = @(
            (Get-Record -PackageDir $packageDir -Kind "sbom" -RelativePath "sbom/Loom-integrity-fixture.cdx.json"),
            (Get-Record -PackageDir $packageDir -Kind "sbom" -RelativePath "sbom/Loom-integrity-fixture.spdx.json")
        )
        provenance = (Get-Record -PackageDir $packageDir -Kind "provenance" -RelativePath "provenance/build-provenance.json")
        checksums = "checksums.sha256"
        sourceGitDirty = $false
        sourcePaths = @(".")
    }

    if ($CiStaging) {
        Remove-Item -LiteralPath @($desktopZipPath, "$desktopZipPath.sha256")
        $manifest.artifacts = @($cliRecord, $cliSidecarRecord, $pluginSdkRecord, $pluginSdkSidecarRecord)
    }

    if ($ForwardSlashPaths) {
        foreach ($record in @($manifest.exes + $manifest.artifacts + @($manifest.buildInfo))) {
            $record.path = ([string]$record.path).Replace("\", "/")
        }
        $manifest.cliArtifact.path = ([string]$manifest.cliArtifact.path).Replace("\", "/")
        $manifest.pluginSdkArtifact.path = ([string]$manifest.pluginSdkArtifact.path).Replace("\", "/")
    }

    Write-Utf8NoBom -Path (Join-Path $packageDir "manifest.json") -Value (($manifest | ConvertTo-Json -Depth 20) + [Environment]::NewLine)
    Write-PackageChecksums -PackageDir $packageDir
    return $packageDir
}

function Invoke-VerifierSuccess {
    param([string]$PackageDir)
    $result = Invoke-LoomReleaseVerifierProcess -VerifierPath $verifyPath -PackageDir $PackageDir
    Assert-Equal 0 $result.exitCode "Valid integrity fixture must pass: $($result.output)"
}

function Invoke-VerifierFailure {
    param([string]$PackageDir, [string]$ExpectedMessage)
    $result = Invoke-LoomReleaseVerifierProcess -VerifierPath $verifyPath -PackageDir $PackageDir
    Assert-True ($result.exitCode -ne 0) "Tampered fixture unexpectedly passed."
    Assert-True ($result.output.Contains($ExpectedMessage)) "Expected failure text was not reported: $ExpectedMessage$([Environment]::NewLine)$($result.output)"
}

New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null
try {
    $valid = New-IntegrityFixture -Name "valid"
    Invoke-VerifierSuccess -PackageDir $valid
    $stage = New-IntegrityFixture -Name "ci-staging" -CiStaging
    Invoke-VerifierFailure -PackageDir $stage -ExpectedMessage "Manifest must contain exactly one desktop payload ZIP."
    $stagingResult = Invoke-LoomReleaseVerifierProcess -VerifierPath $verifyPath -PackageDir $stage -VerifyCiStaging
    Assert-Equal 0 $stagingResult.exitCode "Clean CI staging must pass: $($stagingResult.output)"
    Assert-Equal $false ($stagingResult.output | ConvertFrom-Json).desktopZipVerified "Staging must not report ZIP verification."
    Write-FixtureFile -PackageDir $stage -RelativePath "Loom.exe" -Content "tampered executable"
    Write-PackageChecksums -PackageDir $stage
    $stagingTamper = Invoke-LoomReleaseVerifierProcess -VerifierPath $verifyPath -PackageDir $stage -VerifyCiStaging
    Assert-True ($stagingTamper.exitCode -ne 0) "CI staging accepted a changed executable even though manifest digest remained unchanged."
    $nonCi = Invoke-LoomReleaseVerifierProcess -VerifierPath $verifyPath -PackageDir $valid -VerifyCiStaging
    Assert-True ($nonCi.exitCode -ne 0 -and $nonCi.output.Contains("-VerifyCiStaging requires")) "Non-CI packages must not opt out of ZIP verification."

    foreach ($optional in @("arts", "frameworks")) {
        $legacy = New-IntegrityFixture -Name "stale-$optional"
        Write-FixtureFile -PackageDir $legacy -RelativePath "packages\$optional\legacy.zip" -Content "stale"
        Write-PackageChecksums -PackageDir $legacy
        Invoke-VerifierFailure -PackageDir $legacy -ExpectedMessage "Default Loom release must not contain optional plugin payload"
    }
    $embedded = New-IntegrityFixture -Name "embedded-framework" -FrameworkInDesktopZip
    Invoke-VerifierFailure -PackageDir $embedded -ExpectedMessage "Payload ZIP contents do not match executable/support files."
    $stale = New-IntegrityFixture -Name "framework-metadata"
    $manifestPath = Join-Path $stale "manifest.json"
    $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
    $manifest | Add-Member -NotePropertyName frameworkCatalog -NotePropertyValue @{}
    Write-Utf8NoBom -Path $manifestPath -Value ($manifest | ConvertTo-Json -Depth 20)
    Write-PackageChecksums -PackageDir $stale
    Invoke-VerifierFailure -PackageDir $stale -ExpectedMessage "must not declare optional plugin catalog field"

    $noNewline = New-IntegrityFixture -Name "sidecar-no-newline" -SidecarMode no-newline
    Invoke-VerifierSuccess -PackageDir $noNewline

    $forwardSlash = New-IntegrityFixture -Name "forward-slash-paths" -ForwardSlashPaths
    Invoke-VerifierSuccess -PackageDir $forwardSlash

    $extraRoot = New-IntegrityFixture -Name "extra-root" -ExtraRootExecutable
    Invoke-VerifierFailure -PackageDir $extraRoot -ExpectedMessage "Loom desktop package root must contain exactly one executable named Loom.exe."

    $extraCli = New-IntegrityFixture -Name "extra-cli" -ExtraCliEntry
    Invoke-VerifierFailure -PackageDir $extraCli -ExpectedMessage "Loom CLI ZIP must contain exactly one loom.exe entry."

    $sdkReadmeMismatch = New-IntegrityFixture -Name "sdk-readme-mismatch" -PluginSdkReadmeMismatch
    Invoke-VerifierFailure -PackageDir $sdkReadmeMismatch -ExpectedMessage "Plugin SDK protocol README does not match the release source."

    . $layoutPath
    $layoutError = $null
    try {
        [void](Get-LoomReleaseLayout -PackageDir $extraCli -CliExtractRoot (Join-Path $extraCli "extracted"))
        throw "Malformed CLI ZIP unexpectedly passed shared layout validation."
    }
    catch {
        $layoutError = $_.Exception.Message
    }
    Assert-True ($layoutError.Contains("Loom CLI ZIP must contain exactly one loom.exe entry.")) "Shared layout helper did not reject malformed CLI ZIP: $layoutError"

    $traversalZip = Join-Path $tempRoot "traversal.zip"
    New-TraversalZip -ZipPath $traversalZip
    $traversalError = $null
    try {
        [void](Get-LoomArchiveFileEntries -ZipPath $traversalZip)
        throw "Traversal archive unexpectedly passed shared entry validation."
    }
    catch {
        $traversalError = $_.Exception.Message
    }
    Assert-True ($traversalError.Contains("Invalid Loom archive entry: ..\escape\")) "Shared layout helper did not reject directory traversal: $traversalError"

    $whitespaceZip = Join-Path $tempRoot "whitespace-entry.zip"
    New-WhitespaceEntryZip -ZipPath $whitespaceZip
    $whitespaceError = $null
    try {
        [void](Get-LoomArchiveFileEntries -ZipPath $whitespaceZip)
        throw "Whitespace-named archive entry unexpectedly passed validation."
    }
    catch {
        $whitespaceError = $_.Exception.Message
    }
    Assert-True ($whitespaceError.Contains("Invalid Loom archive entry:")) "Whitespace-named ZIP file was discarded instead of rejected: $whitespaceError"

    $validExtractRoot = Join-Path $tempRoot "valid-extraction"
    $validLayout = Get-LoomReleaseLayout -PackageDir $valid -CliExtractRoot $validExtractRoot
    $extractedFiles = @(Get-ChildItem -LiteralPath $validExtractRoot -Recurse -File)
    Assert-Equal 1 $extractedFiles.Count "Valid CLI extraction must produce exactly one file."
    Assert-True ([string]::Equals($extractedFiles[0].Name, "loom.exe", [System.StringComparison]::Ordinal)) "Valid CLI extraction produced an unexpected file name."
    Assert-True (Test-Path -LiteralPath $validLayout.cliExe -PathType Leaf) "Valid CLI extraction did not return the loom.exe path."

    $staleExtractRoot = Join-Path $tempRoot "stale-extraction"
    New-Item -ItemType Directory -Path $staleExtractRoot -Force | Out-Null
    Write-FixtureFile -PackageDir $staleExtractRoot -RelativePath "stale.txt" -Content "stale"
    $staleExtractionError = $null
    try {
        [void](Get-LoomReleaseLayout -PackageDir $valid -CliExtractRoot $staleExtractRoot)
        throw "Non-empty CLI extraction destination unexpectedly passed validation."
    }
    catch {
        $staleExtractionError = $_.Exception.Message
    }
    Assert-True ($staleExtractionError.Contains("Loom CLI extraction destination must be empty:")) "Non-empty CLI extraction destination was not rejected: $staleExtractionError"

    $reparsePackage = New-IntegrityFixture -Name "runtime-reparse"
    $reparseRuntime = Join-Path $reparsePackage "runtime"
    $externalRuntime = Join-Path $tempRoot "external-runtime"
    New-Item -ItemType Directory -Path $externalRuntime -Force | Out-Null
    Write-FixtureFile -PackageDir $externalRuntime -RelativePath "loom-daemon.exe" -Content "external-daemon"
    Remove-Item -LiteralPath $reparseRuntime -Recurse -Force
    $reparseCreated = $false
    try {
        New-Item -ItemType Junction -Path $reparseRuntime -Target $externalRuntime -ErrorAction Stop | Out-Null
        $reparseCreated = $true
    }
    catch {
        Write-Warning "Skipping runtime reparse regression because junction creation is unavailable: $($_.Exception.Message)"
    }
    if ($reparseCreated) {
        try {
            $reparseError = $null
            try {
                [void](Get-LoomReleaseLayout -PackageDir $reparsePackage)
                throw "Runtime reparse point unexpectedly passed shared layout validation."
            }
            catch {
                $reparseError = $_.Exception.Message
            }
            Assert-True ($reparseError.Contains("Loom release paths must not contain reparse points:")) "Runtime reparse point was not rejected: $reparseError"
        }
        finally {
            if (Test-Path -LiteralPath $reparseRuntime) {
                [System.IO.Directory]::Delete($reparseRuntime)
            }
        }
    }

    $metadata = New-IntegrityFixture -Name "metadata-mismatch" -CliMetadataMismatch
    Invoke-VerifierFailure -PackageDir $metadata -ExpectedMessage "Loom CLI artifact metadata mismatch."

    $entryCase = New-IntegrityFixture -Name "entry-case-mismatch" -CliEntryCaseMismatch
    Invoke-VerifierFailure -PackageDir $entryCase -ExpectedMessage "Loom CLI artifact entry must be loom.exe."

    $kindCase = New-IntegrityFixture -Name "kind-case-mismatch" -CliKindCaseMismatch
    Invoke-VerifierFailure -PackageDir $kindCase -ExpectedMessage "Loom CLI artifact metadata mismatch."

    $artifactNaming = New-IntegrityFixture -Name "artifact-naming" -ArtifactNamingMismatch
    Invoke-VerifierFailure -PackageDir $artifactNaming -ExpectedMessage "Desktop ZIP name does not match the manifest version."

    $pluginSdkPath = New-IntegrityFixture -Name "plugin-sdk-path" -PluginSdkPathMismatch
    Invoke-VerifierFailure -PackageDir $pluginSdkPath -ExpectedMessage "Plugin SDK ZIP path does not match its name."

    $desktopSidecar = New-IntegrityFixture -Name "desktop-sidecar" -SidecarMode desktop-wrong
    Invoke-VerifierFailure -PackageDir $desktopSidecar -ExpectedMessage "ZIP checksum sidecar content mismatch for Loom-integrity-fixture-windows-x64.zip."

    $cliSidecar = New-IntegrityFixture -Name "cli-sidecar" -SidecarMode cli-wrong
    Invoke-VerifierFailure -PackageDir $cliSidecar -ExpectedMessage "ZIP checksum sidecar content mismatch for Loom-CLI-integrity-fixture-windows-x64.zip."

    $extraSidecarLine = New-IntegrityFixture -Name "sidecar-extra-line" -SidecarMode extra-line
    Invoke-VerifierFailure -PackageDir $extraSidecarLine -ExpectedMessage "ZIP checksum sidecar content mismatch for Loom-integrity-fixture-windows-x64.zip."

    Write-Output "Loom release integrity tamper contract passed."
}
finally {
    if (Test-Path -LiteralPath $tempRoot) { Remove-Item -LiteralPath $tempRoot -Recurse -Force }
}
