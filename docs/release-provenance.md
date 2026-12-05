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
