& {
    . (Join-Path $repoRoot "scripts/LoomReleaseLayout.ps1")
    . (Join-Path $buildModuleRoot "Common.ps1")
    . (Join-Path $buildModuleRoot "Catalog.ps1")
    . (Join-Path $buildModuleRoot "PreparedLogs.ps1")
    . (Join-Path $buildModuleRoot "Execution.ps1")
    $scratch = Join-Path $env:TEMP ("loom-prepared-contract-" + [guid]::NewGuid().ToString("N"))
    $old = Join-Path $scratch "old"
    $new = Join-Path $scratch "new"
    try {
        [void][IO.Directory]::CreateDirectory((Join-Path $old "logs"))
        [void][IO.Directory]::CreateDirectory((Join-Path $new "logs"))
        $catalog = Get-LoomCatalog
        $commands = foreach ($command in $catalog.commands) {
            $log = "logs/$($command.logName)"
            Write-Utf8NoBom -Path (Join-Path $old $log) -Value $command.display
            [ordered]@{ display = $command.display; workingDirectory = Get-RepoRelativeOrExternal $command.workingDirectory; logPath = $log }
        }
        $checksums = foreach ($command in $commands) {
            "$((Get-LoomFileDigest (Join-Path $old $command.logPath)).sha256)  $($command.logPath)"
        }
        Write-Ascii -Path (Join-Path $old "checksums.sha256") -Value ($checksums -join "`n")
        $manifest = @{ commands = $commands }
        $records = @(Get-LoomPreparedBuildRecords $old $manifest $catalog.commands)
        Assert-Equal 3 $records.Count "Prepared packages must inherit the three desktop build commands."
        Copy-LoomPreparedBuildLogs $old $new $records
        foreach ($record in $records) {
            Assert-Equal $record.sha256 (Get-LoomFileDigest (Join-Path $new $record.logPath)).sha256 "Prepared package lost its build log."
        }
        $commands[0].logPath = "../unrelated.log"
        $rejected = $false
        try { $null = @(Get-LoomPreparedBuildRecords $old $manifest $catalog.commands) }
        catch { $rejected = $_.Exception.Message -like "*command provenance is missing*" }
        Assert-True $rejected "Prepared provenance must reject unrecognized log paths."

        $tampered = Join-Path $scratch "tampered"
        [void][IO.Directory]::CreateDirectory((Join-Path $tampered "logs"))
        Write-Utf8NoBom -Path (Join-Path $old $records[0].logPath) -Value "modified"
        $rejected = $false
        try { Copy-LoomPreparedBuildLogs $old $tampered $records }
        catch { $rejected = $_.Exception.Message -like "*log checksum mismatch*" }
        Assert-True $rejected "Prepared provenance must reject modified logs."
    } finally {
        if (Test-Path -LiteralPath $scratch) {
            Assert-LoomPathHasNoReparsePoints -RootPath $env:TEMP -Path $scratch
            Remove-Item -LiteralPath $scratch -Recurse -Force
        }
    }
}
