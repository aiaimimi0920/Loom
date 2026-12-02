[CmdletBinding()]
param(
    [switch]$Full,
    [string]$GitRange,
    [switch]$DryRun
)

<# Owns local diff-scoped test selection so developers run only impacted Rust and desktop lanes. #>

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
Push-Location -LiteralPath $repoRoot
try {
    $pythonCmd = if (Get-Command python -ErrorAction SilentlyContinue) { "python" } else { "python3" }
    $forceFlag = if ($Full) { "true" } else { "false" }
    $tmpDir = Join-Path $repoRoot ".tmp"
    New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
    $tierJsonPath = Join-Path $tmpDir "ci-test-tier.json"
    $selection = if ($GitRange) { @("--git-range", $GitRange) } else { @("--local-diff") }
    & $pythonCmd .\scripts\ci_test_tier.py @selection --force-full $forceFlag --output-file $tierJsonPath
    if ($LASTEXITCODE -ne 0) {
        throw "ci_test_tier.py failed with exit code $LASTEXITCODE"
    }
    $plan = Get-Content -Raw -Encoding UTF8 -LiteralPath $tierJsonPath | ConvertFrom-Json
    Write-Host ("Selected Loom test tier: {0} ({1})" -f $plan.tier, $plan.reason)

    if ($DryRun) {
        Write-Output ($plan | ConvertTo-Json -Depth 10)
        exit 0
    }

    if ($plan.tier -eq "skip") {
        Write-Host "Documentation-only diff detected; skipping heavy Rust and desktop test suites."
        exit 0
    }

    if ([bool]$plan.run_rust_workspace) {
        if ($plan.tier -eq "slim" -and -not [string]::IsNullOrWhiteSpace([string]$plan.filter)) {
            & cargo nextest run --locked --workspace --config-file .config/nextest.toml --no-tests=fail -E ([string]$plan.filter)
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        }
        else {
            & cargo nextest run --locked --workspace --config-file .config/nextest.toml --no-tests=fail
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
            & cargo test --doc --locked --workspace -- --test-threads=1
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        }
    }

    if ([bool]$plan.run_desktop_ui) {
        & npm --prefix .\apps\desktop run typecheck
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        & npm --prefix .\apps\desktop test
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if ([bool]$plan.run_tauri) {
        & cargo nextest run --locked --manifest-path .\apps\desktop\src-tauri\Cargo.toml --config-file .config/nextest.toml
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if ([bool]$plan.run_runtime_host) {
        & cargo nextest run --locked --manifest-path .\framework-packages\runtime-host\Cargo.toml --config-file .config/nextest.toml
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
}
finally {
    Pop-Location
}
