# Rebuild the Windows desktop release from source

This archive corresponds to the Windows desktop ZIP and Plugin SDK named in
`build-binding.json`. It records the two application source commits, the native
library digest, and the binary archive and SBOM digests. The desktop combination
uses the GNU GPL version 3 (`COPYING.COMBINED`). Source components keep their
individual licenses and notices, including Loom's MIT or Apache-2.0 option and
aria2's GPL-2.0-or-later license.

## What is included

- `Project/Loom` and `nas_home/NeuroDesign`: immutable Git trees used to build
  the release, including build scripts and lockfiles. Do not change their
  relative layout: the desktop resolves the Neuro UI through a local path.
- `cargo-vendor`: registry source for the three locked Rust workspaces.
  `Project/Loom/.cargo/config.toml` redirects Cargo to this directory.
- `npm-sources/inventory.json`: the exact npm runtime archives verified against
  the desktop lockfile, plus preferred source for each implemented package.
  This includes the upstream Git revision when the npm archive has only compiled
  output, and verified source-bearing maps for Radix packages. Two registry
  releases have unpublished version-bump commits; the bundle includes the
  verified predecessor archives and checks every member other than `package.json`
  for byte equality. The current archives still provide the exact metadata.
- `libaria2`: upstream aria2 source, bridge, build scripts, toolchain Dockerfile,
  licensing, link map, receipt, and five SHA-256-verified GCC/MinGW source
  materials for the statically linked runtime.

## Build

Use the versions in `Project/Loom/.github/workflows/release-tag.yml`. Provide
Windows x64 with MSVC and Windows SDK build tools, WebView2, Rust, Git, PowerShell,
Node.js and npm. These general-purpose tools are not part of the application
source. `npm ci` obtains the build-only tools from the two included lockfiles.

1. Rebuild the native DLL with `libaria2/Dockerfile` on a Linux x86-64 Docker
   host. Mount a writable copy of `libaria2` at `/build` and run the offline
   container command in `Project/Loom/scripts/Build-LoomLibAria2.ps1`, using
   the bundled `aria2-1.37.0.tar.xz`. The DLL must match `build-binding.json`.
2. In `nas_home/NeuroDesign`, run `npm ci --no-audit --no-fund`, then
   `node scripts/build.mjs --library --theme neuro`.
3. In `Project/Loom`, run
   `cargo build --frozen --release -p loom-daemon -p loom-cli -p loom-plugin-cli`.
4. In `Project/Loom/apps/desktop`, run `npm ci --no-audit --no-fund`, then
   `npm run tauri build -- --no-bundle --frozen`.
5. Use `Project/Loom/scripts/build-release.ps1` and its `build-release/Catalog.ps1`
   for the exact desktop and SDK file layout. The formal provenance flow
   requires the recorded Git checkouts; an extracted source tree without Git
   metadata does not claim to be the original signed build. A local rebuild
   need not have the same binary hash as the hosted release.
