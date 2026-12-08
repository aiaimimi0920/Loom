# Release Provenance

A publishable Loom release must be built from a clean Git worktree and pass all dependency-security, layout, integrity, and smoke gates.

## Internal development candidates vs. formal releases

Internal manual-testing candidates use the same `build-release.ps1` entrypoint without ad-hoc packaging scripts:

```powershell
.\scripts\build-release.ps1 -VersionId internal-YYYYMMDD-test -OutputRoot C:/work/output `
  -DevelopmentOnly -LibAria2BuildRoot C:/work/pinned-libaria2
```

- `-DevelopmentOnly` rebuilds current source (permitting a dirty worktree), requires an `internal-` `VersionId` prefix, cannot be combined with `-RequireCleanSource` or `-PreparedPayloadRoot`, and stamps `formalReleaseApproved=false` in `manifest.json` and provenance outputs.
- On Windows desktop builds, `libaria2` still validates the pinned DLL SHA-256, build receipt, and current `bridge.cpp` and `build.sh` digests without altering `releaseApproved` in `security/libaria2-runtime.json`.
- `Build Windows` rebuilds the pinned DLL on a Linux runner and passes the checked runtime inputs to the Windows smoke job. Selected `main` pushes build and verify the clean staged desktop layout without writing a desktop ZIP; the same CLI and Plugin SDK archives, layout, SBOM, checksums and runtime smokes are still checked. PR and scheduled verification still exercise the desktop ZIP. To download a desktop candidate, dispatch `Build Windows`: it runs the full package verification and retains the three ZIPs and sidecars as a short-lived Actions artifact, not a GitHub Release.
- Server editions (`-Edition web` or `-Edition api`) delegate to `scripts/Build-LoomServerEdition.ps1` to produce `<VersionId>-web` or `<VersionId>-api` bundles containing `loom-daemon` and `loom`.

Before building a formal release tag, run the lockfile inventory contract and live OSV vulnerability gate (see `docs/DEPENDENCY_SECURITY.md`):

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\tests\Test-DependencySecurityContract.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Invoke-DependencySecurityScan.ps1
```

Then build and verify from a clean worktree:

```powershell
.\scripts\build-release.ps1 `
  -VersionId Vx.y.z `
  -OutputRoot .\release\Loom `
  -RequireCleanSource `
  -LibAria2BuildRoot C:/work/pinned-libaria2

.\scripts\verify-release.ps1 `
  -PackageDir .\release\Loom\Vx.y.z `
  -RunSmoke `
  -RequireCleanSource
```

Formal manifests must record `gitDirty=false`, `sourceGitDirty=false`, and `sourcePaths: ["."]`.

## Package layout and integrity

- **Desktop package (`-Edition desktop`)**: contains one root executable (`Loom.exe`), the sidecar daemon (`runtime/loom-daemon.exe`) and host support files. No runtime framework ZIPs, business Arts, MCP servers or capability packages (including OCR models) are bundled.
- **Optional framework packages**: `scripts/Build-LoomArtFrameworkPackages.ps1 -OutputRoot <separate-directory>` produces one ZIP and SHA-256 sidecar per framework, independently of the desktop ZIP. Use a fresh output directory outside the desktop candidate. `scripts/tests/Test-ArtFrameworkPackageContract.ps1 -ArtifactRoot <separate-directory>` verifies the four packages. Distribution through a trusted store requires its own publishing/signing step; building the ZIPs does not publish them.
- **CLI & Plugin SDK ZIPs**: `Loom-CLI-<versionId>-windows-x64.zip` contains only `loom.exe`; `Loom-Plugin-SDK-<versionId>-windows-x64.zip` contains `loom-plugin.exe`, public JSON Schemas, SDK templates, conformance harnesses, and plugin docs.
- **Container & server editions (`-Edition web | api`)**: daemon-first (`loom-daemon` + `loom`), without the Tauri desktop shell. `web` embeds the compiled management UI served under `/ui/`; `api` omits static UI assets.

`verify-release.ps1` binds artifact names, relative paths, byte lengths, and SHA-256 digests to `manifest.json`, checks every `.zip.sha256` sidecar, rejects unexpected root executables, and verifies that `checksums.sha256` covers every release file except itself. Negative tamper coverage lives in `scripts/tests/Test-ReleaseIntegrityTamper.ps1`, `Test-StandaloneReleaseContract.ps1`, and `Test-StandaloneLayout.ps1`.

## Bounded smoke diagnostics and teardown

- **Plugin boundary diagnostics**: failed Windows candidate smoke runs emit a sanitized `plugin-boundary-diagnostic.json` (capped at 4 KiB: phase name, fixed request ID, elapsed ms, socket state, message counts, and exception types/lines without raw payloads, paths, or logs), protected by `Test-PluginBoundaryDiagnostics.ps1`, `Test-PluginBoundarySmokeContract.ps1`, and `Test-PluginBoundaryCleanup.ps1`.
- **MCP smoke diagnostics**: failed PR candidate smoke runs export only `mcp-smoke-diagnostic.json` (max 8 files, 16 KiB/file, 32 records/file, no reparse points or raw logs).
- **Packaged QR projection smoke**: `scripts/Invoke-LoomQrProjectionSmoke.ps1 -PackageDir .\release\Loom\Vx.y.z` verifies Ed25519 invitation confirmation, image updates, retries, restart recovery, unlink, and revocation against the packaged daemon.
- **Smoke process teardown**: `Invoke-LoomFrameworkArtStoreOtterSmoke.ps1` pins parent/child OS process handles (verifying parent PID and creation-time ordering) and enforces a shared monotonic 5-second exit budget, verified by `Test-FrameworkSmokeCleanup.ps1`.

## GitHub Actions attestations, draft verification, and recovery

- `.github/workflows/release-tag.yml` triggers on canonical uppercase numeric tags (`V[0-9]+.[0-9]+.[0-9]+`, rejecting suffix tags). It resolves the tag to the workflow event commit, runs the reusable dependency-security scan on that commit, and uses the same commit for packaging. Manual dispatch must be from the default branch at the tagged commit; retry a historical failed run instead of dispatching it from a different commit.
- Dispatch `Release Tag` on the default branch **without a tag** to build and verify the exact current commit without publishing. This mode retains only the release-input manifest; it does not create a tag, a draft or a public binary artifact.
- The tag and candidate workflows share the pinned Linux `libaria2` build. The Windows tag build assembles the [combined desktop's corresponding source](WINDOWS_CORRESPONDING_SOURCE.md), verifies the three vendored Rust resolutions offline, and binds the binary ZIPs, source and SBOM by digest. The standalone engine materials in the candidate input are not equivalent to this archive.
- Tag builds publish the desktop ZIP, Plugin SDK ZIP, and corresponding-source TAR.GZ with individual `.sha256` sidecars. Build and smoke jobs have read-only repository access. A separate publish job verifies the transferred receipt and assets before obtaining a draft or attesting the files. The desktop SBOM attestation refers only to the desktop ZIP. Optional packages maintained by `loom-plugin` remain separate store releases.
- Trusted repository verification fetches the draft by exact release ID, confirms asset completeness, byte counts and GitHub-reported SHA-256 digests against the local files, and rechecks the tag before flipping `draft` to `false`.
- `.github/workflows/release-recovery.yml` opens or updates a tracking issue on failed tag runs and permits at most one automatic failed-job rerun strictly for transient infrastructure steps (checkout, toolchain setup, cache, or read-only preflight)—never for security, compile, test, smoke, or digest mismatches.

## Cross-product release qualification

For coordinated Otter + Loom releases, retain commit-bound evidence for clean-source builds in both repositories, strict effective-code-line compliance, OSV dependency scans, packaged `verify-release.ps1 -RunSmoke -RequireCleanSource`, native Otter Surface/Bridge runs, and applicable [Tile Wall protocol checks](../protocol/WALL_PROTOCOL.md). Dirty worktree candidates (`-DevelopmentOnly`) remain local diagnostic builds and never substitute for a clean formal release.

### Official Art Node rollout

Before using any release key, exercise the Windows loopback store trial with an explicitly generated `trial-only-…` key. Build the actual Art and MCP ZIPs with `loom-plugin/scripts/build_examples.py` and `build_stock.py`, the framework ZIPs with `Build-LoomArtFrameworkPackages.ps1`, and the AssetLibrary Worker with `pnpm build` in the AssetLibrary checkout. Pass absolute paths to the Worker `index.js`, the test executable printed by Cargo, and the fresh artifacts:

```powershell
cargo test --locked -p loom-daemon --no-default-features --features runtime-defaults,scoped-tests,test-cloud --lib --no-run
node scripts/tests/Test-LoomOfficialArtStore.mjs <AssetLibraryRepo> <WorkerIndex> <DaemonTestExe> <ExamplesOut> <StockOut> <FrameworkOut> <TestTrustJson>
```

The trial applies the local Worker schema, publishes unmodified test-signed ZIPs to local D1/R2, and uses an isolated Loom registry. Require six `OFFICIAL_ART_INSTALLED` entries and three `OFFICIAL_ART_EXECUTED` entries (compression, color transfer, and A/B). It uses synthetic accounts and a test transport; it is not production admission, third-party API verification, or Otter UI acceptance.

For the stock candidate, use the same test-signed stock Art, `stock-api` and MCP framework ZIPs. On Windows, set `LOOM_STOCK_TRIAL_ART`, `LOOM_STOCK_TRIAL_MCP`, `LOOM_STOCK_TRIAL_FRAMEWORK` and `LOOM_STOCK_TRIAL_TRUST` to their absolute local `C:` paths and the trial publisher's public trust JSON. Use a disposable test temp directory, no stock provider credentials, and network access to the public quote provider. Run:

```powershell
cargo nextest run --locked -p loom-daemon --no-default-features --features runtime-defaults,scoped-tests,test-art --config-file .config/nextest.toml --run-ignored ignored-only --no-capture --no-tests=fail -E 'test(official_stock_trial_uses_signed_local_art_and_real_quote)'
```

The test uses `require_trusted`, rejects execution before approval, and checks and acknowledges a real quote through a paired Device session. Disabling and re-enabling the device must reject the old credential with HTTP 401. The same key must be able to issue a fresh session and obtain a new grant and quote without new Art consent. Revoking the Art consent then blocks grants even with the new session. `OFFICIAL_STOCK_ART` prints the three ZIP digests and the rotation checks. This is a read-only test of the Loom action path, not acceptance of Otter TLS reconnection, foreground refresh, or each upstream feed.

For the native Otter joint run, first build the `otter-native` library test executable from the Otter checkout with `cargo test --locked --manifest-path native/Cargo.toml -p otter-native --lib --features test-surface,test-loom --no-run`. Set `OTTER_NATIVE_TEST_EXE` to that exact executable and replace the filter above with `test(official_stock_joint_runs_in_otter_quickjs)`. Require `OFFICIAL_STOCK_OTTER_JOINT` with the same ZIP digests, a rendered formal quote and revocation enforcement.

For the sustained native test, additionally set `LOOM_STOCK_TRIAL_SUSTAIN=1`. Build the Loom
library test executable with the same `runtime-defaults,scoped-tests,test-art` features and
`--lib --no-run`, then invoke that executable directly with
`--exact tests::local_art_http::official_stock_joint_runs_in_otter_quickjs --ignored --nocapture`.
Use an isolated `TEMP`/`TMP` under `linshi` and allow up to nine minutes after build. Require
`sustained.elapsedMs > 300000`, interim quotes, and a real quote from the same native worker
after the original five-minute grant expired and was replaced. The test uses public read-only
quotes over an isolated Loom TLS Device session. It does not claim foreground desktop or
Device session rotation coverage.

For the reconnect test, set `LOOM_STOCK_TRIAL_RECONNECT=1` and run the same exact test.
It stops the isolated TLS listener after the initial quote, verifies that refresh publishes
no quote, then invalidates the old Device session without changing the paired key or Art
approval. After restoring the listener, require `reconnected.oldSessionRejected`,
`distinctDeviceSession`, `freshExecutionGrant`, `newInstance`, and a fresh rendered quote.
This is a native worker test, not a foreground reconnect or automatic reopen claim.

1. Obtain the `neuro.official` key ID and Ed25519 public key from the existing authorized signing environment. Have the publisher owner independently confirm both values. Enroll only `{ "keyId": "...", "publicKey": "..." }` in `crates/loom_plugin_security/src/official_publisher.json` on the reviewed release commit; `null` means **not enrolled**. Do not copy the full signing-key document or obtain the pin from a store package.
2. From the Plugin SDK built from that commit, run `loom-plugin trust official-pin`. Require success and compare its `publisherId`, `keyId`, and `publicKey` with the independently approved values and each signed dependency and Art ZIP. This check is not a substitute for actually verifying the complete ZIP signature and contents in a new Loom profile.
3. Use the existing AssetLibrary publishing controls. Read back the official runtimes before publishing the six Arts. Separately verify the image-search MCP through the ordinary catalog. Have the store release owner review the six Art resource IDs, qualified IDs, and signed ZIP digests in AssetLibrary's `approvedLoomArts`. Check that the ordinary publication catalog returns `official: true` for those exact releases; the ZIP's self-declared publisher and `signed` flag are not approval. Then use an ordinary fresh account with no `plugin-trust.json` to install and run each node on the packaged Loom and Otter. Existing profiles with an explicit trust store are not overwritten and may require deliberate administrator enrollment.

### Official runtime download gate

On Windows x64, prepare a reviewed public JSON receipt from the original release artifacts, not
from AssetLibrary responses. Its top-level fields are `pin` (`keyId` and `publicKey` only) and
`artifacts` (exactly `process`, `mcp`, `cloud_api`, `workflow`, and `stock-api`). Each artifact
has a `version` (an exact SemVer; `stock-api` must be `2.9.0`) and a lowercase `sha256` of the
signed ZIP. The four framework entries can be taken from the reviewed build's `summary.json`.

From the reviewed Loom release commit, set `LOOM_OFFICIAL_RUNTIME_READBACK` to the absolute
receipt path and `TEMP`/`TMP` to the configured scratch directory. Run:

```powershell
cargo nextest run --locked -p loom-daemon --no-default-features --features runtime-defaults,scoped-tests,test-cloud --config-file .config/nextest.toml --run-ignored ignored-only --no-capture --no-tests=fail -E 'test(production_official_runtime_readback)'
```

Require five `OFFICIAL_RUNTIME_READBACK production` rows and a passing test in the same run.
This only uses the production downloader, a disposable local profile, and the separately approved
pin embedded in the build. Missing enrollment, a trial pin, or a mismatch stops before network I/O.
The ZIP digest, signature, identity and version must all match; the stock MCP is not started.
This gate neither publishes nor changes cloud state, and it does not replace the ordinary-account
desktop acceptance. `Test-LoomOfficialArtStore.mjs` exercises the same verification with distinct
`local-trial` output against local Worker/D1/R2 and a test-only signer.
