[CmdletBinding()]
param(
    [ValidateSet("workspace-nightly", "daemon-unit", "canvas", "live", "wall", "projection", "art", "cloud", "suite")]
    [string]$Scope = "daemon-unit"
)

<# Owns fast inner-loop Rust typechecking and domain-scoped daemon test execution. #>

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
Push-Location -LiteralPath $repoRoot
try {
    if ($Scope -eq "workspace-nightly") {
        $previousTarget = $env:CARGO_TARGET_DIR
        $previousFlags = $env:RUSTFLAGS
        try {
            $env:CARGO_TARGET_DIR = Join-Path $repoRoot "target\nightly-check"
            $env:RUSTFLAGS = "-Z threads=6"
            & cargo +nightly check --locked --workspace --lib
            exit $LASTEXITCODE
        }
        finally {
            if ($null -eq $previousTarget) { Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue } else { $env:CARGO_TARGET_DIR = $previousTarget }
            if ($null -eq $previousFlags) { Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue } else { $env:RUSTFLAGS = $previousFlags }
        }
    }

    if ($Scope -eq "daemon-unit") {
        & cargo nextest run --locked -p loom-daemon --lib --config-file .config/nextest.toml --no-default-features --features runtime-defaults,scoped-tests
        exit $LASTEXITCODE
    }

    $featureName = "test-$Scope"
    & cargo nextest run --locked -p loom-daemon --lib --config-file .config/nextest.toml --no-default-features --features "runtime-defaults,$featureName"
    exit $LASTEXITCODE
}
finally {
    Pop-Location
}
