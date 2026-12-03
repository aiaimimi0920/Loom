<# Owns one release-script responsibility: deterministic streaming ZIP archive creation. #>

function Remove-LoomArchiveStage {
    param([Parameter(Mandatory = $true)][string]$Stage)

    if (Test-Path -LiteralPath $Stage) {
        $stageFullPath = [System.IO.Path]::GetFullPath($Stage)
        Assert-LoomPathHasNoReparsePoints -RootPath $stageFullPath -Path $stageFullPath
        $pending = [System.Collections.Generic.Stack[string]]::new()
        $directories = [System.Collections.Generic.List[string]]::new()
        $pending.Push($stageFullPath)
        while ($pending.Count -gt 0) {
            $directory = $pending.Pop()
            $directories.Add($directory)
            foreach ($item in @(Get-ChildItem -LiteralPath $directory -Force)) {
                if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                    throw "Loom release paths must not contain reparse points: $($item.FullName)"
                }
                if ($item.PSIsContainer) {
                    $pending.Push($item.FullName)
                }
                else {
                    Assert-LoomPathHasNoReparsePoints -RootPath $stageFullPath -Path $item.FullName
                    ([System.IO.FileInfo]$item).Delete()
                }
            }
        }
        foreach ($directory in @($directories | Sort-Object { $_.Length } -Descending)) {
            Assert-LoomPathHasNoReparsePoints -RootPath $stageFullPath -Path $directory
            [System.IO.Directory]::Delete($directory, $false)
        }
    }
}

function Write-LoomZipArchive {
    param(
        [Parameter(Mandatory = $true)][string]$ZipPath,
        [Parameter(Mandatory = $true)][object[]]$Entries
    )

    Add-Type -AssemblyName System.IO.Compression
    $resolvedZipPath = [System.IO.Path]::GetFullPath($ZipPath)
    $parentDir = Split-Path -Parent $resolvedZipPath
    New-Item -ItemType Directory -Path $parentDir -Force | Out-Null
    Assert-LoomPathHasNoReparsePoints -RootPath $parentDir -Path $parentDir

    $seenEntries = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::OrdinalIgnoreCase)
    $validated = [System.Collections.Generic.SortedDictionary[string,object]]::new([StringComparer]::Ordinal)
    foreach ($item in @($Entries)) {
        $sourcePath = [System.IO.Path]::GetFullPath([string]$item.source)
        if (-not (Test-Path -LiteralPath $sourcePath -PathType Leaf)) {
            throw "Required Loom archive input is missing: $sourcePath"
        }
        $trustedRoot = if ($null -ne $item.PSObject.Properties["root"] -and -not [string]::IsNullOrWhiteSpace([string]$item.root)) {
            [System.IO.Path]::GetFullPath([string]$item.root)
        }
        else {
            Split-Path -Parent $sourcePath
        }
        Assert-LoomPathHasNoReparsePoints -RootPath $trustedRoot -Path $sourcePath
        $safeRelative = Assert-LoomSafeRelativePath -RelativePath ([string]$item.relativePath)
        if (-not $seenEntries.Add($safeRelative)) {
            throw "Duplicate Loom archive entry: $safeRelative"
        }
        $zipEntryName = $safeRelative.Replace("\", "/")
        $validated.Add($zipEntryName, [pscustomobject]@{
            Source = $sourcePath
            EntryName = $zipEntryName
            Extension = [System.IO.Path]::GetExtension($safeRelative)
        })
    }

    $partial = Join-Path $parentDir ([guid]::NewGuid().ToString("N") + ".partial")
    $zipStream = [System.IO.FileStream]::new($partial, 'CreateNew', 'ReadWrite', 'None', 64KB)
    try {
        try {
            Write-LoomZipEntries -Stream $zipStream -Records $validated.Values
        }
        finally {
            $zipStream.Dispose()
        }
        # Publish only a fully closed archive; File.Move never overwrites another candidate.
        [System.IO.File]::Move($partial, $resolvedZipPath)
    }
    finally {
        if ([System.IO.File]::Exists($partial)) {
            Assert-LoomPathHasNoReparsePoints -RootPath $parentDir -Path $partial
            [System.IO.File]::Delete($partial)
        }
    }
}

function Write-LoomZipEntries {
    param([System.IO.Stream]$Stream, $Records)
    $fixedTimestamp = [DateTimeOffset]::new(1980, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
    $archive = [System.IO.Compression.ZipArchive]::new($Stream, 'Create', $true)
    try {
        foreach ($record in $Records) {
            # Nested signed package ZIPs are already deflate-compressed; store them directly to avoid double compression.
            $level = if ([string]::Equals([string]$record.Extension, ".zip", [System.StringComparison]::OrdinalIgnoreCase)) {
                [System.IO.Compression.CompressionLevel]::NoCompression
            }
            else {
                [System.IO.Compression.CompressionLevel]::Optimal
            }
            $entry = $archive.CreateEntry([string]$record.EntryName, $level)
            $entry.LastWriteTime = $fixedTimestamp
            $inputStream = [System.IO.FileStream]::new(
                [string]$record.Source,
                [System.IO.FileMode]::Open,
                [System.IO.FileAccess]::Read,
                [System.IO.FileShare]::Read,
                64KB,
                [System.IO.FileOptions]::SequentialScan
            )
            $entryStream = $null
            try {
                $entryStream = $entry.Open()
                $inputStream.CopyTo($entryStream, 65536)
            }
            finally {
                try { if ($null -ne $entryStream) { $entryStream.Dispose() } }
                finally { $inputStream.Dispose() }
            }
        }
    }
    finally {
        $archive.Dispose()
    }
}

function New-PayloadZip {
    param(
        [string]$Destination,
        [string]$ResolvedVersionId,
        [object[]]$PayloadRecords
    )

    $packageDir = Resolve-LoomPackageRelativePath -PackageDir $Destination -RelativePath "packages"
    New-Item -ItemType Directory -Path $packageDir -Force | Out-Null
    Assert-LoomPathHasNoReparsePoints -RootPath $Destination -Path $packageDir

    $entries = foreach ($record in $PayloadRecords) {
        $relativePath = Assert-LoomSafeRelativePath -RelativePath ([string]$record.path)
        $source = Resolve-LoomPackageRelativePath -PackageDir $Destination -RelativePath $relativePath
        [pscustomobject]@{
            root = $Destination
            source = $source
            relativePath = $relativePath
        }
    }
    $zipName = "Loom-$ResolvedVersionId-$targetName.zip"
    $zipPath = Resolve-LoomPackageRelativePath -PackageDir $packageDir -RelativePath $zipName
    Write-LoomZipArchive -ZipPath $zipPath -Entries @($entries)
    $zipDigest = Get-LoomFileDigest -Path $zipPath
    $zipHash = $zipDigest.sha256
    $zipShaPath = "$zipPath.sha256"
    Write-Ascii -Path $zipShaPath -Value "$zipHash  $zipName`r`n"
    $sidecarDigest = Get-LoomFileDigest -Path $zipShaPath
    return @(
        [ordered]@{
            kind = "desktop-zip"
            role = "desktop"
            name = $zipName
            path = "packages\$zipName"
            bytes = [int64]$zipDigest.bytes
            sha256 = $zipHash
        }
        [ordered]@{
            kind = "zip-sha256"
            name = "$zipName.sha256"
            path = "packages\$zipName.sha256"
            bytes = [int64]$sidecarDigest.bytes
            sha256 = $sidecarDigest.sha256
        }
    )
}

function New-CliZip {
    param(
        [string]$Destination,
        [string]$ResolvedVersionId,
        [object]$CliArtifact
    )

    $packageDir = Resolve-LoomPackageRelativePath -PackageDir $Destination -RelativePath "packages"
    New-Item -ItemType Directory -Path $packageDir -Force | Out-Null
    Assert-LoomPathHasNoReparsePoints -RootPath $Destination -Path $packageDir
    if (-not (Test-Path -LiteralPath $CliArtifact.source -PathType Leaf)) {
        throw "Required Loom CLI build input is missing: $($CliArtifact.source)"
    }
    $zipName = "Loom-CLI-$ResolvedVersionId-$targetName.zip"
    $zipPath = Resolve-LoomPackageRelativePath -PackageDir $packageDir -RelativePath $zipName
    Write-LoomZipArchive -ZipPath $zipPath -Entries @(
        [pscustomobject]@{
            source = [string]$CliArtifact.source
            relativePath = [string]$CliArtifact.entryName
        }
    )
    $zipDigest = Get-LoomFileDigest -Path $zipPath
    $zipHash = $zipDigest.sha256
    $zipShaPath = "$zipPath.sha256"
    Write-Ascii -Path $zipShaPath -Value "$zipHash  $zipName`r`n"
    $sidecarDigest = Get-LoomFileDigest -Path $zipShaPath
    return @(
        [ordered]@{
            kind = "cli-zip"
            role = "cli"
            name = $zipName
            path = "packages\$zipName"
            bytes = [int64]$zipDigest.bytes
            sha256 = $zipHash
        }
        [ordered]@{
            kind = "cli-zip-sha256"
            role = "cli"
            name = "$zipName.sha256"
            path = "packages\$zipName.sha256"
            bytes = [int64]$sidecarDigest.bytes
            sha256 = $sidecarDigest.sha256
        }
    )
}

function New-PluginSdkZip {
    param(
        [string]$Destination,
        [string]$ResolvedVersionId,
        [object]$PluginSdkArtifact
    )

    $packageDir = Resolve-LoomPackageRelativePath -PackageDir $Destination -RelativePath "packages"
    New-Item -ItemType Directory -Path $packageDir -Force | Out-Null
    Assert-LoomPathHasNoReparsePoints -RootPath $Destination -Path $packageDir
    if (-not (Test-Path -LiteralPath $PluginSdkArtifact.pluginCliSource -PathType Leaf)) {
        throw "Required Loom plugin CLI build input is missing: $($PluginSdkArtifact.pluginCliSource)"
    }
    $entries = [System.Collections.Generic.List[object]]::new()
    $entries.Add([pscustomobject]@{
        source = [string]$PluginSdkArtifact.pluginCliSource
        relativePath = [string]$PluginSdkArtifact.pluginCliEntryName
    })
    foreach ($file in $PluginSdkArtifact.files) {
        if (-not (Test-Path -LiteralPath $file.source -PathType Leaf)) {
            throw "Required Loom plugin SDK file is missing: $($file.source)"
        }
        $entries.Add([pscustomobject]@{
            source = [string]$file.source
            relativePath = [string]$file.destinationRelativePath
        })
    }
    $zipName = "Loom-Plugin-SDK-$ResolvedVersionId-$targetName.zip"
    $zipPath = Resolve-LoomPackageRelativePath -PackageDir $packageDir -RelativePath $zipName
    Write-LoomZipArchive -ZipPath $zipPath -Entries $entries.ToArray()
    $zipDigest = Get-LoomFileDigest -Path $zipPath
    $zipHash = $zipDigest.sha256
    $zipShaPath = "$zipPath.sha256"
    Write-Ascii -Path $zipShaPath -Value "$zipHash  $zipName`r`n"
    $sidecarDigest = Get-LoomFileDigest -Path $zipShaPath
    return @(
        [ordered]@{
            kind = "plugin-sdk-zip"
            role = "plugin-sdk"
            name = $zipName
            path = "packages\$zipName"
            bytes = [int64]$zipDigest.bytes
            sha256 = $zipHash
        }
        [ordered]@{
            kind = "plugin-sdk-zip-sha256"
            role = "plugin-sdk"
            name = "$zipName.sha256"
            path = "packages\$zipName.sha256"
            bytes = [int64]$sidecarDigest.bytes
            sha256 = $sidecarDigest.sha256
        }
    )
}
