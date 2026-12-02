[CmdletBinding()]
param(
    [ValidateSet("all", "archive", "signature", "dependency", "network", "process", "lifecycle")]
    [string]$Case = "archive"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))

function ConvertTo-GitHubCommandValue {
    param([string]$Value)
    return $Value.Replace("%", "%25").Replace("`r", "%0D").Replace("`n", "%0A")
}

function Stop-CargoTest {
    param([string]$Message)
    $title = ConvertTo-GitHubCommandValue -Value "Malicious plugin case $Case"
    $detail = ConvertTo-GitHubCommandValue -Value $Message
    Write-Output "::error title=${title}::$detail"
    throw $Message
}

function Invoke-CargoTest {
    param([string[]]$Arguments)
    Push-Location -LiteralPath $repoRoot
    try {
        $previousErrorActionPreference = $ErrorActionPreference
        try {
            $ErrorActionPreference = "Continue"
            $listedTests = @(& cargo test --locked @Arguments -- --list 2>$null)
            $listExitCode = $LASTEXITCODE
        }
        finally {
            $ErrorActionPreference = $previousErrorActionPreference
        }
        if ($listExitCode -ne 0) {
            Stop-CargoTest "cargo test discovery failed: $($Arguments -join ' ')"
        }
        $testCount = @($listedTests | Where-Object { $_ -match ': test$' }).Count
        if ($testCount -lt 1) {
            Stop-CargoTest "No cargo tests matched: $($Arguments -join ' ')"
        }
        $testTail = [System.Collections.Generic.Queue[string]]::new()
        $previousErrorActionPreference = $ErrorActionPreference
        try {
            $ErrorActionPreference = "Continue"
            & cargo test --locked @Arguments 2>&1 | ForEach-Object {
                $line = $_.ToString()
                Write-Output $line
                if ($testTail.Count -ge 40) {
                    [void]$testTail.Dequeue()
                }
                $testTail.Enqueue($line)
            }
            $testExitCode = $LASTEXITCODE
        }
        finally {
            $ErrorActionPreference = $previousErrorActionPreference
        }
        if ($testExitCode -ne 0) {
            $diagnostic = @($testTail.ToArray() | Select-Object -Last 20) -join " | "
            if ($diagnostic.Length -gt 2000) {
                $diagnostic = $diagnostic.Substring($diagnostic.Length - 2000)
            }
            Stop-CargoTest "cargo test failed: $($Arguments -join ' '). Tail: $diagnostic"
        }
    }
    finally {
        Pop-Location
    }
}

# Both runners use literal test-name substrings; an empty name selects the whole package.
$caseTargets = [ordered]@{
    archive = [ordered]@{
        loom_security = @("archive::tests::rejects_case_collisions_and_windows_reserved_names")
        loom_tool_registry = @("framework::tests::lifecycle::framework_package_rejects_unsafe_zip_paths")
    }
    signature = [ordered]@{
        loom_plugin_security = @("")
        "loom-plugin-cli" = @("cli_sign_trust_pack_install_conformance_and_revoke_e2e")
        loom_tool_registry = @(
            "framework::tests::lifecycle::framework_rollback_rejects_tampered_or_revoked_previous_package",
            "install::tests::activation::art_integrity_and_rollback_reject_revoked_publisher_versions"
        )
    }
    dependency = @{
        loom_tool_registry = @(
            "dependency::tests",
            "install::tests::install_core::rejects_remote_binary_without_sha256_before_downloading",
            "framework::tests::recovery::framework_readiness_rejects_tampered_lockfile",
            "install::tests::activation::art_integrity_verification_rejects_package_and_lockfile_tampering"
        )
    }
    network = @{ loom_security = @("network::tests") }
    process = [ordered]@{
        loom_process = @("")
        loom_mcp = @("mcp::tests::stdio::stdio_client_times_out_and_terminates_hung_server")
        loom_tool_registry = @("framework::tests::policy::permission_modes_audit_by_default_and_strictly_reject_unenforced_capabilities")
    }
    lifecycle = @{
        loom_tool_registry = @(
            "framework::tests::recovery::framework_recovery",
            "install::tests::recovery::art_recovery",
            "install::tests::recovery::art_rollback_rejects_unsafe_previous_pointer",
            "framework::tests::recovery::framework_uninstall_tombstone_recovery_restores_or_finishes_from_registry_state",
            "install::tests::recovery::art_uninstall_tombstone_recovery_restores_or_finishes_from_registry_state",
            "framework::tests::recovery::framework_version_retention_keeps_active_previous_and_history_limit",
            "install::tests::recovery::art_version_retention_keeps_active_previous_and_writable_state"
        )
    }
}

$useNextest = $null -ne (Get-Command cargo-nextest -ErrorAction SilentlyContinue)
$selectedCases = if ($Case -eq "all") { $caseTargets.Keys } else { $Case }
$packageArgs = @()
$clauses = @()
foreach ($activeCase in $selectedCases) {
    foreach ($entry in $caseTargets[$activeCase].GetEnumerator()) {
        $package = $entry.Key
        if ($useNextest -and $packageArgs -notcontains $package) {
            $packageArgs += @("-p", $package)
        }
        foreach ($testName in $entry.Value) {
            if ($useNextest) {
                $clause = "package(=$package)"
                if ($testName) { $clause = "($clause & test(~$testName))" }
                $clauses += $clause
            } else {
                $arguments = @("-p", $package)
                if ($testName) { $arguments += $testName }
                Invoke-CargoTest $arguments
            }
        }
    }
}

if ($useNextest) {
    Push-Location -LiteralPath $repoRoot
    try {
        $expr = $clauses -join " | "
        $previousErrorActionPreference = $ErrorActionPreference
        try {
            $ErrorActionPreference = "Continue"
            & cargo nextest run --locked @packageArgs --config-file .config/nextest.toml --profile ci --no-tests=fail -E $expr
            $exitCode = $LASTEXITCODE
        }
        finally {
            $ErrorActionPreference = $previousErrorActionPreference
        }
        if ($exitCode -ne 0) {
            Stop-CargoTest "cargo nextest failed for malicious plugin case '$Case' ($expr)"
        }
    }
    finally {
        Pop-Location
    }
}

Write-Output "Malicious plugin package case '$Case' passed."
