# Sample Arts, MCP Server Packages, and Surface Prototypes

Loom ships source-built sample Arts (`art-packages/samples/`), standalone MCP server packages (`mcp-server-packages/`), and `loom.surface.v1` acceptance prototypes (`art-packages/surface-prototypes/`) to exercise every official Framework (`process`, `cloud_api`, `mcp`, `workflow`) without hardcoding Art-specific branches into `loom-daemon` or Otter.

## 1. Image Search (`neuro.official/custom-image-search` & `neuro-image-search`)

- **Packages**: `art-packages/samples/image-search` (`mcp` framework) depends on the standalone `neuro.official/neuro-image-search` MCP server package (`mcp-server-packages/image-search`).
- **Cross-platform MCP entrypoints**: `mcp.server.json` declares `runtime/image-search-mcp.ps1` on Windows and `entry.platforms.linux = "runtime/image-search-mcp.mjs"` on Linux, running over stdio with zero runtime `npm install` or `npx` calls.
- **Scoped credentials**: **Brave API Key** is configured via the Art dependency view or MCP Hub (`PUT /v1/mcp/servers/neuro-image-search/credentials`) and injected only into the managed MCP child process as `BRAVE_API_KEY`. Parameters typed `secret` cannot be downgraded by `secret: false` and never enter `art-user-settings.json`, Otter sessions, workflow exports, or result metadata.
- **Execution & schema validation**: `inputs: []` marks Image Search as a generator node with no upstream screenshot input. The `mcp` framework validates tool arguments against `tools/list` `inputSchema` (rejecting `$ref`, `allOf`/`anyOf`/`oneOf`, and undeclared fields when `additionalProperties: false`), while package-local PowerShell modules normalize Brave candidates (`source` page URL vs. `url` image URL), enforce address/redirect/byte-bounded downloads, and emit thumbnails plus the selected formal image output.
- **Contract tests**: `scripts/tests/Test-LoomImageSearchMcpServer.ps1` and `scripts/tests/Test-LoomSampleArtInstallExecution.ps1`.

## 2. Stock Monitor (`neuro.official/custom-stock-monitor` & `stock-api`)

`art-packages/samples/stock-monitor` is a `loom.surface.v1` + `mcp` market-data Art covering A-share (`SH`, `SZ`, `BJ`), Hong Kong (`HK`), and US (`US`) equities (quotes, intraday/5D/calendar/minute charts with volume and MA5, 10-level depth, tape, and up to 8 favorites). Data is informational only and exposes no order-placement or trading operations.

- **Pinned MCP runtime**: depends on `neuro.official/stock-api` (`=2.9.0`, `mcp-server-packages/stock-api`), which bundles vendored npm `stock-api` `2.7.3`, a Node implementation of the `pysnowball` `0.1.8` REST contract, and Node `22.22.2` for Windows x64. Provenance and digests are verified against `runtime/UPSTREAM.json`, `runtime/PYSNOWBALL.json`, and `runtime/node-runtime.json`. PowerShell runtime files keep UTF-8 BOMs for Windows PowerShell 5.1 compatibility while speaking UTF-8 JSON over stdio.
- **Providers & optional credential**: aggregate quotes/history use `eastmoney`; live tape/depth support `auto`, `xueqiu`, and `pysnowball` (using optional `pysnowball_token` -> `LOOM_PYSNOWBALL_TOKEN` when configured, falling back to Xueqiu in `auto` mode without leaking token values into Surface state or formal outputs).
- **Polling & freshness bounds**: default symbol `SZ000034`, configurable HTTP poll cadence (`1..=300` s, default `5` s; `>= 30` s when market is closed; full snapshot upgrade ~60 s without overlapping ticks). Open-market quote/tape freshness is 90 s and depth is 120 s; MCP cache retains at most 64 entries (`5 MiB` max upstream payload, quote TTL 120 s, series TTL 15 min, depth TTL 45 s).
- **Surface state & output**: history is capped at 2,000 rows (240 chart points, 8 visible table rows). A-share/HK use red-up/green-down; US uses green-up/red-down. Updates emit `patches` once with `statePatch: {}` in the accompanying result so authoritative state is preserved without retransmitting collections; the sole formal output port is `quote`. `metadata.mcp.calls` allows up to 8 uniquely named calls per session, and empty `surfaceActions.calls` execute locally without spawning an MCP process.
- **Contract tests**: `scripts/tests/Test-LoomStockApiMcpServer.ps1`, `Test-LoomStockMonitorArt.ps1`, `Test-LoomStockMonitorProcess.ps1`, `Test-LoomStockMonitorSurface.mjs`, `Test-LoomMcpServerPackageContract.ps1`, and `Test-LoomSampleArtPackageContract.ps1`.

## 3. Workflow sample (`neuro.official/custom-image-blend-compress-workflow`)

`art-packages/samples/image-blend-compress` demonstrates declarative `workflow` framework composition over two separately installed `process` child Arts (`neuro.official/custom-image-blend-script` and `neuro.official/custom-1770146354922`) without bundling child code:

- Accepts `input` and `reference` images plus `mix_ratio` (`0..=100`, default `50`) and `quality_num` (`60..=100`, default `90`, `lossless: false`).
- `compress` declares `needs: [blend]`, consumes `${{ nodes.blend.outputs.output_base64 }}`, and publishes the workflow's `primaryOutput` via `node_result`; upstream `blend` failure aborts the DAG immediately.

Build all sample Art and MCP server packages from the repository root with:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Build-LoomMcpServerPackages.ps1 -OutputRoot .\.loom-art-store-data\mcp-servers
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Build-LoomSampleArtPackages.ps1 -OutputRoot .\.loom-art-store-data\arts
```

## 4. Surface v1 acceptance prototypes (`art-packages/surface-prototypes`)

Three standalone `loom.surface.v1` + `process` packages used by `scripts/Invoke-LoomSurfacePrototypeSmoke.ps1` (kept in a separate catalog from `art-packages/samples`):

- `stock-card`: text, buttons, inputs, continuous/commit events, and streaming patches.
- `dashboard`: lists, progress indicators, host-brokered `resourceUploads` image updates, and multi-attachment fanout.
- `form`: parameter validation, host-owned high-risk action confirmation, formal result commits, and cancelable execution.

Build deterministic prototype ZIPs, `.sha256` sidecars, and `surface-prototypes.catalog.json` with:

```powershell
.\scripts\build-surface-prototypes.ps1
```
