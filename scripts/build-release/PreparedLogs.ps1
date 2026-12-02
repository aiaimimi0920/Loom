<# Owns validation and copying of build logs inherited from a prepared desktop payload. #>
function Get-LoomPreparedBuildRecords {
    param([string]$Root, $Manifest, [object[]]$ExpectedCommands)

    $checksums = Resolve-LoomPackageRelativePath -PackageDir $Root -RelativePath "checksums.sha256"
    Assert-LoomPathHasNoReparsePoints -RootPath $Root -Path $checksums
    $lines = (Read-LoomBoundedTextFile -Path $checksums -MaxBytes 4MB) -split '\r?\n'
    foreach ($command in $ExpectedCommands) {
        $relative = "logs/$($command.logName)"
        $working = Get-RepoRelativeOrExternal -Path $command.workingDirectory
        $records = @($Manifest.commands | Where-Object {
            ([string]$_.logPath).Replace('\', '/') -ceq $relative -and
                [string]$_.display -ceq $command.display -and [string]$_.workingDirectory -ceq $working
        })
        if ($records.Count -ne 1) { throw "Prepared Loom build command provenance is missing or ambiguous: $relative" }
        $source = Resolve-LoomPackageRelativePath -PackageDir $Root -RelativePath $relative
        Assert-LoomPathHasNoReparsePoints -RootPath $Root -Path $source
        $pattern = '^([0-9a-f]{64})  ' + [regex]::Escape($relative) + '$'
        $hashes = @($lines -cmatch $pattern)
        if ($hashes.Count -ne 1 -or (Get-Item -LiteralPath $source).Length -gt 17MB) {
            throw "Prepared Loom build log is oversized or missing its checksum: $relative"
        }
        [ordered]@{
            display = $command.display
            workingDirectory = $working
            logPath = $relative
            sha256 = $hashes[0].Substring(0, 64)
            inherited = $true
        }
    }
}

function Copy-LoomPreparedBuildLogs {
    param([string]$Root, [string]$Destination, [object[]]$Records)

    foreach ($record in $Records) {
        $source = Resolve-LoomPackageRelativePath -PackageDir $Root -RelativePath $record.logPath
        $target = Resolve-LoomPackageRelativePath -PackageDir $Destination -RelativePath $record.logPath
        Assert-LoomPathHasNoReparsePoints -RootPath $Root -Path $source
        Assert-LoomPathHasNoReparsePoints -RootPath $Destination -Path (Split-Path -Parent $target)
        Copy-LoomLockedFile -Source $source -Destination $target -MaxBytes 17MB
        if ((Get-LoomFileDigest -Path $target).sha256 -cne $record.sha256) {
            throw "Prepared Loom build log checksum mismatch: $($record.logPath)"
        }
    }
}
