[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))
$workflowRoot = Join-Path $repoRoot ".github\workflows"

function Assert-True {
    param(
        [bool]$Condition,
        [string]$Message
    )

    if (-not $Condition) {
        throw $Message
    }
}

function Assert-Workflow {
    param(
        [string]$Name,
        [string[]]$RequiredText
    )

    $path = Join-Path $workflowRoot $Name
    Assert-True -Condition (Test-Path -LiteralPath $path -PathType Leaf) -Message "Missing GitHub Actions workflow: $Name"
    $raw = Get-Content -Raw -Encoding UTF8 -LiteralPath $path
    foreach ($needle in $RequiredText) {
        Assert-True -Condition $raw.Contains($needle) -Message "Missing required workflow contract in ${Name}: $needle"
    }
    Assert-True -Condition ($raw -notmatch 'github_pat_|ghp_[A-Za-z0-9]+') -Message "Workflow contains a GitHub credential literal: $Name"
    Assert-True -Condition ($raw -notmatch '(?m)^\s*pull_request_target\s*:') -Message "Workflow must not use pull_request_target: $Name"
    Assert-True -Condition ($raw -notmatch 'secrets\.') -Message "Workflow must not depend on repository secrets: $Name"
}

Assert-Workflow -Name "ci.yml" -RequiredText @(
    'name: CI',
    'pull_request:',
    'push:',
    'branches:',
    '- main',
    'workflow_dispatch:',
    'group: ci-${{ github.event.pull_request.number || github.ref }}',
    'cancel-in-progress: true',
    'permissions:',
    'contents: read',
    'runs-on: windows-latest',
    'runs-on: ubuntu-24.04',
    'Verify Linux managed-process isolation prerequisites',
    'profile loom-ci-bwrap /usr/bin/bwrap flags=(unconfined)',
    'test "$(sysctl -n kernel.apparmor_restrict_unprivileged_userns)" = 1',
    'actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09',
    'fetch-depth: 0',
    'actions/setup-node@249970729cb0ef3589644e2896645e5dc5ba9c38',
    'actions/setup-python@6d4fd22b20465ccc0f7354476588e8df7c9ca0e0',
    'actions/upload-artifact@b7c566a772e6b6bfb58ed0dc250532a479d7789f',
    'node-version: "22.22.2"',
    'scripts/tests/codeql-summary.test.mjs',
    'node --test .\scripts\tests\effective-code-lines.test.mjs',
    'node --test .\scripts\tests\dependabot-triage.test.cjs .\scripts\tests\github-release-automation.test.cjs',
    'node .\scripts\effective-code-lines.mjs --mode ratchet --json artifacts/effective-code-lines.json',
    'dtolnay/rust-toolchain@a5f673d0ba8626c3977bb416a1612774bc82181b',
    'taiki-e/install-action@a6b2e2dcd845ddd7f509ce4f3ed3d922b80cc5d9',
    'tool: cargo-nextest@0.9.140',
    'Swatinem/rust-cache@6323deb102c322ba6fcbdcafc7e3dddab59af2b6',
    'python3 scripts/ci_test_tier.py',
    'python3 scripts/ci_previous_failures.py',
    'cargo fmt --all -- --check',
    'slim_packages: ${{ github.event_name == ''pull_request'' && steps.tier.outputs.slim_packages || '''' }}',
    'LOOM_SLIM_PACKAGES: ${{ needs.change-scope.outputs.slim_packages }}',
    '-CommandArguments @("scripts/ci_run_slim.py")',
    'run: python3 scripts/ci_run_slim.py',
    '.\scripts\Invoke-CiCommand.ps1',
    '-CommandArguments @("nextest", "run", "--locked", "--workspace", "--all-targets", "--config-file", ".config/nextest.toml", "--profile", "ci", "--no-tests=fail")',
    'cargo test --doc --locked --workspace -- --test-threads=1',
    'npm ci --no-audit --no-fund',
    'npm run typecheck',
    'npm run build',
    'cargo fmt --manifest-path .\apps\desktop\src-tauri\Cargo.toml -- --check',
    'cargo nextest run --locked --all-targets --manifest-path .\apps\desktop\src-tauri\Cargo.toml --config-file .config/nextest.toml --profile ci',
    'cargo fmt --manifest-path .\framework-packages\runtime-host\Cargo.toml -- --check',
    'cargo nextest run --locked --all-targets --manifest-path .\framework-packages\runtime-host\Cargo.toml --config-file .config/nextest.toml --profile ci',
    '.\scripts\tests\Test-StandaloneLayout.ps1',
    '.\scripts\tests\Test-StandaloneReleaseContract.ps1',
    '.\scripts\tests\Test-FrameworkArtStoreOtterSmokeModules.ps1',
    '.\scripts\tests\Test-SmokeReleaseModules.ps1',
    '.\scripts\tests\Test-ReleaseIntegrityTamper.ps1',
    '.\scripts\tests\Test-OtterCanvasUiContract.ps1',
    '.\scripts\tests\Test-DevelopmentManualContract.ps1',
    '.\scripts\tests\Test-DependencySecurityContract.ps1',
    '.\scripts\tests\Test-CiCommandDiagnostics.ps1',
    '.\scripts\tests\Test-GitHubActionsContract.ps1',
    '.\scripts\tests\Test-CapabilityPluginConformanceContract.ps1',
    '.\scripts\tests\Test-MaliciousPluginPackages.ps1 -Case all',
    'Clean-host plugin SDK, schema, and capability validation',
    'cli_sign_trust_pack_install_conformance_and_revoke_e2e',
    'cargo build --locked -p loom-daemon -p loom-plugin-cli',
    '.\scripts\Invoke-LoomCapabilityPluginConformance.ps1',
    '-PackageId unknown-capability',
    '-EvidenceRoot .\target\capability-plugin-conformance-ci',
    'Exercise capability SDK templates without source imports',
    'capability\Test-Templates.ps1',
    'Build and verify non-OCR reference capability',
    '.\scripts\Build-LoomCapabilityPackage.ps1',
    '.\scripts\Build-LoomCapabilityCatalog.ps1',
    '.\scripts\tests\Test-TextTranslationCapabilityPackage.ps1'
)

$ciPath = Join-Path $workflowRoot "ci.yml"
$ciRaw = Get-Content -Raw -Encoding UTF8 -LiteralPath $ciPath
$validationStep = '      - name: Validate standalone layout before generated output'
$sourceStep = '      - name: Validate read-only source contracts'
$manualStep = '      - name: Check dependency policy for manual CI'
$tamperCommand = '          powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\tests\Test-ReleaseIntegrityTamper.ps1'
$dependencyStep = '      - name: Install desktop dependencies'
$effectiveLineStep = '      - name: Enforce effective-code-line migration ratchet'
$validationIndex = $ciRaw.IndexOf($validationStep, [System.StringComparison]::Ordinal)
$sourceIndex = $ciRaw.IndexOf($sourceStep, [System.StringComparison]::Ordinal)
$manualIndex = $ciRaw.IndexOf($manualStep, [System.StringComparison]::Ordinal)
$tamperIndex = $ciRaw.IndexOf($tamperCommand, [System.StringComparison]::Ordinal)
$dependencyIndex = $ciRaw.IndexOf($dependencyStep, [System.StringComparison]::Ordinal)
$effectiveLineIndex = $ciRaw.IndexOf($effectiveLineStep, [System.StringComparison]::Ordinal)
Assert-True -Condition ($validationIndex -ge 0 -and $validationIndex -lt $tamperIndex -and $tamperIndex -lt $sourceIndex -and $sourceIndex -lt $manualIndex -and $manualIndex -lt $dependencyIndex) -Message "Release and source contracts must run before dependency installation and generated output."
Assert-True -Condition ($effectiveLineIndex -ge 0 -and $effectiveLineIndex -lt $dependencyIndex) -Message "Effective-line ratchet must run before dependency installation and generated output."
$validationBlock = $ciRaw.Substring($validationIndex, $sourceIndex - $validationIndex)
Assert-True -Condition $validationBlock.Contains('        shell: powershell') -Message "Integrity tamper contract validation step must use PowerShell."
$sourceBlock = $ciRaw.Substring($sourceIndex, $manualIndex - $sourceIndex)
Assert-True -Condition ([regex]::IsMatch(
    $sourceBlock,
    '(?m)^          & \.\\scripts\\tests\\Test-DevelopmentManualContract\.ps1\r?$'
)) -Message "Development manual contract must execute in the pre-generated-output source checks."
$manualBlock = $ciRaw.Substring($manualIndex, $dependencyIndex - $manualIndex)
Assert-True -Condition $manualBlock.Contains('if: github.event_name == ''workflow_dispatch''') -Message "Only manually dispatched CI duplicates the dependency policy gate."
Assert-True -Condition ([regex]::IsMatch(
    $manualBlock,
    '(?m)^          & \.\\scripts\\tests\\Test-DependencySecurityContract\.ps1\r?$'
)) -Message "Manual CI must still check the dependency policy."

Assert-Workflow -Name "dependency-security.yml" -RequiredText @(
    'name: Dependency Security',
    'pull_request:',
    'push:',
    'branches: [main]',
    'schedule:',
    'workflow_dispatch:',
    'workflow_call:',
    'group: dependency-security-${{ github.event.pull_request.number || inputs.checkout-ref || github.ref }}',
    'cancel-in-progress: ${{ github.event_name == ''pull_request'' }}',
    'actions: read',
    'contents: read',
    'security-events: write',
    'ghcr.io/google/osv-scanner@sha256:8108ae94eadea5a02c9bec6e646909d5b790b44bd62d7f5b7f0b1d6d0ffc7734',
    'ref: ${{ inputs.checkout-ref || github.sha }}',
    'inputs.checkout-ref == '''' && steps.report.outputs.report_valid == ''true''',
    '--config=/github/workspace/security/osv-scanner.toml',
    '--lockfile=/github/workspace/Cargo.lock',
    '--lockfile=/github/workspace/apps/desktop/src-tauri/Cargo.lock',
    '--lockfile=/github/workspace/framework-packages/runtime-host/Cargo.lock',
    '--lockfile=/github/workspace/apps/desktop/package-lock.json',
    'wait-for-processing: true',
    'name: Scan committed dependency locks',
    'run: ./scripts/tests/Test-DependencySecurityContract.ps1',
    'default: true'
)

Assert-Workflow -Name "codeql.yml" -RequiredText @(
    'name: CodeQL',
    'pull_request:',
    'push:',
    'schedule:',
    'workflow_dispatch:',
    'group: codeql-${{ github.event.pull_request.number || github.ref }}',
    'cancel-in-progress: ${{ github.event_name == ''pull_request'' }}',
    'actions: read',
    'contents: read',
    'security-events: write',
    'runs-on: ubuntu-latest',
    'actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09',
    'persist-credentials: false',
    '["javascript-typescript","rust","actions"]',
    'language: ${{ fromJSON(needs.scope.outputs.languages) }}',
    'name: CodeQL gate summary',
    'needs: [scope, analyze]',
    'CODEQL_ACTION_DIFF_INFORMED_QUERIES: "false"',
    'build-mode: none',
    'github/codeql-action/init@1bd86f2fdb4b86187fa4059f16f31a3202acc9ea',
    'queries: security-extended',
    'github/codeql-action/analyze@1bd86f2fdb4b86187fa4059f16f31a3202acc9ea'
)

Assert-Workflow -Name "build-windows.yml" -RequiredText @(
    'name: Build Windows',
    'branches:',
    '- main',
    'workflow_dispatch:',
    'group: build-windows-${{ github.event_name }}-${{ github.event_name == ''workflow_dispatch'' && github.run_id || github.ref }}',
    'cancel-in-progress: true',
    'permissions:',
    'contents: read',
    'runs-on: windows-latest',
    'actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09',
    'persist-credentials: false',
    'actions/setup-node@249970729cb0ef3589644e2896645e5dc5ba9c38',
    'node-version: "22.22.2"',
    'dtolnay/rust-toolchain@a5f673d0ba8626c3977bb416a1612774bc82181b',
    'Swatinem/rust-cache@6323deb102c322ba6fcbdcafc7e3dddab59af2b6',
    '.\scripts\Invoke-CiCommand.ps1',
    'Standalone Loom build failed',
    'Standalone Loom verification failed',
    '.\scripts\build-release.ps1',
    '.\scripts\verify-release.ps1',
    '-RunSmoke',
    'CI_STAGE_ONLY: ${{ github.event_name == ''push'' && github.ref == ''refs/heads/main'' }}',
    'if ($env:CI_STAGE_ONLY -eq ''true'') { $arguments += "-SkipDesktopZip" }',
    'if ($env:CI_STAGE_ONLY -eq ''true'') { $arguments += "-VerifyCiStaging" }',
    'Retain manually requested Windows archives',
    'name: loom-windows-candidate-${{ github.sha }}',
    'packages/*.zip.sha256',
    'actions/upload-artifact@b7c566a772e6b6bfb58ed0dc250532a479d7789f',
    'needs: [change-scope, native-input, build]',
    '-LibAria2BuildRoot',
    'uses: ./.github/workflows/windows-native-input.yml',
    'if-no-files-found: error'
)

Assert-Workflow -Name "windows-native-input.yml" -RequiredText @(
    'workflow_call:',
    'name: loom-libaria2-${{ github.sha }}',
    'persist-credentials: false',
    'Build-LoomLibAria2.ps1 -OutputRoot $root -Container',
    'Get-LoomNativeSourceMaterials.ps1',
    'if-no-files-found: error'
)

Assert-Workflow -Name "release-tag.yml" -RequiredText @(
    'name: Release Tag',
    'run-name: ${{ (github.event_name == ''push'' || inputs.tag != '''') && ''Publish Loom release'' || ''Validate Loom release inputs (no publication)'' }}',
    "tags:",
    "- 'V[0-9]+.[0-9]+.[0-9]+'",
    'workflow_dispatch:',
    'group: release-tag-${{ github.event_name == ''workflow_dispatch'' && inputs.tag || github.ref_name }}',
    'cancel-in-progress: false',
    'contents: write',
    'id-token: write',
    'attestations: write',
    'uses: ./.github/workflows/dependency-security.yml',
    'checkout-ref: ${{ github.sha }}',
    'needs: [release-ref, dependency-security, native-input]',
    'needs: [release-ref, dependency-security, release]',
    'uses: ./.github/workflows/windows-native-input.yml',
    'eventSha: context.sha',
    'security-events: write',
    'actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09',
    'persist-credentials: false',
    'actions/setup-node@249970729cb0ef3589644e2896645e5dc5ba9c38',
    'node-version: "22.22.2"',
    'dtolnay/rust-toolchain@a5f673d0ba8626c3977bb416a1612774bc82181b',
    'resolveReleaseTag',
    'readProductTag',
    'New-LoomReleaseSource.ps1',
    'verifyReleaseInputs',
    '.\scripts\Invoke-CiCommand.ps1',
    'Tagged Loom build failed',
    'Tagged Loom verification failed',
    '.\scripts\build-release.ps1',
    '.\scripts\verify-release.ps1',
    '-RunSmoke',
    '-RequireCleanSource',
    'actions/attest-build-provenance@e8998f949152b193b063cb0ec769d69d929409be',
    'actions/attest-sbom@bd218ad0dbcb3e146bd073d1d9c6d78e08aa8a0b',
    'softprops/action-gh-release@efb35369e0ad2afab669f228072c1b0d510eae64',
    'actions/github-script@3a2844b7e9c422d3c10d287c895573f7108da1b3',
    'Check release publication state',
    '.github/scripts/release-publication.cjs',
    'id: draft-release',
    'draft: true',
    'steps.draft-release.outputs.id',
    'Verify assets and publish draft release',
    'Remove failed draft release',
    'generate_release_notes: true',
    'fail_on_unmatched_files: true',
    '.zip.sha256',
    'Loom-${{ env.LOOM_TAG }}-windows-x64.zip',
    'Loom-${{ env.LOOM_TAG }}-windows-x64.zip.sha256',
    'Loom-Plugin-SDK-${{ env.LOOM_TAG }}-windows-x64.zip',
    'Loom-Plugin-SDK-${{ env.LOOM_TAG }}-windows-x64.zip.sha256',
    'Loom-${{ env.LOOM_TAG }}-corresponding-source.tar.gz',
    'Loom-${{ env.LOOM_TAG }}-corresponding-source.tar.gz.sha256'
)

$releaseWorkflowPath = Join-Path $workflowRoot "release-tag.yml"
$releaseWorkflowRaw = Get-Content -Raw -Encoding UTF8 -LiteralPath $releaseWorkflowPath
$readOnlyBuild = ($releaseWorkflowRaw -split '(?m)^  publish:\s*$', 2)[0]
Assert-True -Condition (-not $readOnlyBuild.Contains('contents: write')) -Message "Release build must not have publication permissions."
Assert-True -Condition ($releaseWorkflowRaw -notmatch 'needs\.release-ref\.outputs\.commit') -Message "Release jobs must use the immutable event SHA, not a workflow output, for checkout and evidence."
$nativeWorkflowRaw = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $workflowRoot "windows-native-input.yml")
Assert-True -Condition ($nativeWorkflowRaw -notmatch '(?m)^\s+ref:') -Message "Reusable native build must use the default event checkout without accepting a ref."
$publicFilesStart = $releaseWorkflowRaw.IndexOf('          files: |', [System.StringComparison]::Ordinal)
$publicFilesEnd = $releaseWorkflowRaw.IndexOf('          fail_on_unmatched_files: true', $publicFilesStart, [System.StringComparison]::Ordinal)
Assert-True -Condition ($publicFilesStart -ge 0 -and $publicFilesEnd -gt $publicFilesStart) -Message "Loom public release files block is missing."
$publicFiles = $releaseWorkflowRaw.Substring($publicFilesStart, $publicFilesEnd - $publicFilesStart)
foreach ($storeOnly in @('Build-LoomStockPlugins.ps1', 'stock-api.zip', 'custom-stock-monitor.zip')) {
    Assert-True -Condition (-not $releaseWorkflowRaw.Contains($storeOnly)) -Message "Loom tag workflow must not build or publish independent store plugins: $storeOnly"
}
foreach ($hiddenAsset in @('Loom-CLI-', 'sbom/', 'provenance/', 'manifest.json', 'checksums.sha256')) {
    Assert-True -Condition (-not $publicFiles.Contains($hiddenAsset)) -Message "Loom public release must not upload maintainer asset: $hiddenAsset"
}

Assert-Workflow -Name "release-recovery.yml" -RequiredText @(
    'name: Release Recovery',
    'workflow_run:',
    '- Release Tag',
    '- completed',
    'permissions: {}',
    'github.event.workflow_run.event == ''push'' ||',
    'github.event.workflow_run.event == ''workflow_dispatch'' &&',
    'github.event.workflow_run.display_title == ''Publish Loom release''',
    'actions: write',
    'contents: read',
    'issues: write',
    'group: release-recovery-${{ github.event.workflow_run.id }}',
    'cancel-in-progress: false',
    'ref: ${{ github.event.repository.default_branch }}',
    'persist-credentials: false',
    'actions/github-script@3a2844b7e9c422d3c10d287c895573f7108da1b3',
    '.github/scripts/release-recovery.cjs'
)

Assert-Workflow -Name "dependabot-triage.yml" -RequiredText @(
    'name: Dependabot Triage',
    'workflow_run:',
    '- CI',
    'workflow_dispatch:',
    'actions: read',
    'contents: read',
    'issues: write',
    'pull-requests: write',
    'Classify without merging',
    'ref: ${{ github.event.repository.default_branch }}',
    'persist-credentials: false',
    'actions/github-script@3a2844b7e9c422d3c10d287c895573f7108da1b3',
    '.github/scripts/dependabot-triage.cjs'
)

Assert-Workflow -Name "docker.yml" -RequiredText @(
    'name: Docker',
    'workflow_dispatch:',
    'permissions:',
    'contents: read',
    'security-events: write',
    'runs-on: ubuntu-latest',
    'actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09',
    'docker/setup-buildx-action@f87e5991a6d7451dcb8d9637bfbc97413f497069',
    'docker/build-push-action@c3c9e263c25d99ce0380d002d59b67737d91b0dc',
    '.github/workflows/docker.yml',
    'apps/**',
    'crates/**',
    'protocol/**',
    'prefix="$RUNNER_TEMP/loom-npm"',
    'npm install --global --prefix "$prefix" "npm@$NPM_VERSION"',
    'test "$("$prefix/bin/npm" --version)" = "$NPM_VERSION"',
    '"$prefix/bin" >> "$GITHUB_PATH"',
    'provenance: false',
    'sbom: false',
    'aquasecurity/trivy-action@ed142fd0673e97e23eac54620cfb913e5ce36c25',
    'format: sarif',
    'output: trivy-results.sarif',
    'limit-severities-for-sarif: true',
    'github/codeql-action/upload-sarif@1bd86f2fdb4b86187fa4059f16f31a3202acc9ea',
    "if: always() && steps.trivy.outcome != 'skipped'",
    "if: always() && steps.trivy.outcome == 'failure'"
)

$dockerfile = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $repoRoot "Dockerfile")
Assert-True -Condition $dockerfile.Contains('FROM rust:1.99.1-slim-bookworm AS builder') -Message "Dockerfile must use the pinned Rust 1.99.1 builder."
Assert-True -Condition (-not $dockerfile.Contains('rust:1.91.1')) -Message "Dockerfile must not use the obsolete Rust 1.91.1 builder."

$dockerIgnore = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $repoRoot ".dockerignore")
foreach ($requiredIgnore in @('.tmp/', '**/target/', '**/node_modules/', '**/dist/', 'apps/desktop/', 'release/', 'output/')) {
    Assert-True -Condition $dockerIgnore.Contains($requiredIgnore) -Message "Docker context must ignore generated or unused path: $requiredIgnore"
}

& node --test (Join-Path $PSScriptRoot "neuro-ui-ci-layout.test.cjs") (Join-Path $PSScriptRoot "release-npm-sources.test.mjs")
Assert-True -Condition ($LASTEXITCODE -eq 0) -Message "Pinned UI checkout, workflow paths, or release npm source contract failed."

foreach ($file in Get-ChildItem -LiteralPath @($workflowRoot, (Join-Path $repoRoot '.github/actions')) -Recurse -File -Include '*.yml', '*.yaml') {
    $raw = Get-Content -Raw -Encoding UTF8 -LiteralPath $file.FullName
    foreach ($match in [regex]::Matches($raw, '(?m)^\s*(?:-\s*)?uses:\s+["'']?([^\s"''#]+)')) {
        $action = $match.Groups[1].Value
        if ($action.StartsWith('./')) { continue }
        Assert-True ($action -cmatch '^(?:[^@]+@[0-9a-f]{40}|docker://[^@]+@sha256:[0-9a-f]{64})$') "External action is not pinned in $($file.Name): $action"
        if ($action.StartsWith('actions/checkout@')) {
            $step = $raw.Substring($match.Index + $match.Length) -split '(?m)^\s*-\s+', 2
            Assert-True ($step[0] -cmatch '(?m)^\s*persist-credentials:\s+false\s*$') "Checkout persists credentials in $($file.Name)."
        }
    }
}

Write-Output "Loom GitHub Actions contract passed."
