# Otter, Workflow, and Companion Integration

This document defines Loom's runtime contracts with Otter, declarative/hybrid workflows (`loom.workflow.v1`), and companion desktop applications: global connection control, two-level Host -> App Sessions hierarchy, Live Otter Canvas projection, workflow synchronization and child Art dependencies, multi-device execution/history sync, intra-workflow hybrid terminal relay, Otter display language control, and the Companion App Settings Hub.

## 1. Global Otter<->Loom connection control

Each Otter process connects to one global Loom hub at a time, sharing connection state across all pinned stickers/units (`apps/daemon/src/connection_policy.rs` and `apps/daemon/src/runtime/otter_connection_routes.rs`).

- **Identity & password hashing**: Loom reuses its persistent Ed25519 identity from `offline-projection-peers.json` (`loom-<key-sha256>`) and stores policy in `settings/loom-connection.json` (failing closed on corruption). Optional connection passwords (minimum 8 bytes) are hashed with salted `PBKDF2-HMAC-SHA256` (`600,000` iterations); public endpoints and UDP broadcasts expose only `passwordRequired: bool`.
- **Approval policies**:
  1. **Auto-approve on LAN**: relies strictly on the daemon's own LAN TLS listener marker, never caller-supplied headers or IPs.
  2. **Auto-approve previously connected devices (`authenticated`)**: requires an active `Device` session matching the request public key and a prior `/activate` record.
  3. **Manual approval**: queues requests for explicit administrator decision.
- **HTTP routes**:
  - `GET /v1/otter/identity` (public): returns `loom.connection.v1` Loom ID and non-secret policy flags.
  - `POST /v1/otter/connections/request` (public / optional `Device`): submits device name, Ed25519 public key, and optional password; returns `requestId` and one-time `receipt` (5-minute TTL, 64-slot cap with 16 reserved for authenticated devices, 20 req/min rate limit).
  - `POST /v1/otter/connections/{status,cancel}` (`receipt`): polls or cancels a pending request.
  - `POST /v1/otter/connections/activate` (`Device` + `receipt`): activates or renews the 30-second receipt-based connection lease. Native Otter can report presence using its existing signed locale receiver lease after obtaining a device session.
  - `GET /v1/otter/connections`, `PUT /v1/otter/connections/policy`, `POST /v1/otter/connections/decision` (admin): inspects requests, updates policy/password, or approves/rejects requests.

While the optional HTTPS LAN listener is running (`8766`, see [LAN connection](../protocol/LAN_CONNECTION.md)), Loom broadcasts a `<= 8,192`-byte `loom.connection.v1` UDP hint to `255.255.255.255:49779` every 2 seconds. Discovery reuses the socket on the listener's IPv4 interface and waits without a timer when no listener is running. Otter treats UDP strictly as an unauthenticated hint and pins certificates via TOFU only upon explicit user selection.

## 2. Two-level Host Device -> App Sessions hierarchy and Virtual Screens

`GET /v1/devices/hierarchy` (`apps/daemon/src/runtime/device_hierarchy_routes.rs`) returns `schemaVersion: 3` (`model: "host_to_apps"`):

- **`hosts`**: lists Loom itself plus approved Otter host devices. Startup and explicit `otter://local` registration may prune enabled, offline, unreferenced local aliases and normalize a legacy `Otter Native` label to the machine hostname. Remote pairings remain separate by device ID even if their names or addresses match.
- **Otter-mediated managed devices**: all managed client devices connect through a resident **Otter** agent (decoupled from foreground screen capture so headless/Linux Otter agents share the same device-session and capability-reporting contract; remote MCP servers belong to MCP Hub rather than masquerading as managed devices).
- **`apps` and `connections`**: `apps` reports active Otter sessions (`connected` requires recent signed session activity and either a current receipt-based lease or an active signed locale receiver on the same device epoch; never raw socket counts). Locale reports only establish presence for this view, not permission to pair or execute. `connections` reports transport channels (`local` vs. `device_session`). `terminalAgentSlotReady` remains `null` unless execution readiness is proven, and `terminalWorkerHeartbeatObserved` reflects only a recent (60 s) HTTP relay heartbeat.
- **Unified Devices & Virtual Screens UI**: the workbench **Devices** view presents compact host cards alongside unified **Virtual Screens** (`apps/desktop/src/services/virtualScreens.ts`), combining physical display endpoints and multi-screen Tile Wall layouts (`loom.wall.v1`, see [WALL_PROTOCOL.md](../protocol/WALL_PROTOCOL.md)) in one management surface.

## 3. Live Otter Canvas projection, ports, and wire links

The **Canvas** workbench renders live Otter stickers/nodes, directional input/output ports, Bezier connection wires, and image previews from `GET /v1/hook-bridge/canvas` and `GET /v1/hook-bridge/canvas/sources` (`apps/daemon/src/otter_canvas/` and `apps/daemon/src/runtime/otter_live_*.rs`):

- **Single-row Live Desktop & host selector**: the Canvas header pairs the source switcher (`Live desktop` vs. saved workflows) inline with the host/virtual-screen selector (`?target=device:<deviceId> | wall:<wallId> | display:<outputId> | group:<groupId>`).
- **Conditional polling**: without a validator the GET still returns a plain snapshot.
  `ifCanvasToken=initial` requests `{snapshot, canvasToken}`; echo the returned 64-hex token
  on the same daemon and target for a new envelope or `{"unchanged":true}` (HTTP 200,
  `Cache-Control: no-store`). Tokens are not credentials. The daemon checks access and
  resolves current disk, layout and overlay state first. Only the same immutable document
  can skip serialization; rebuilt views compare the complete snapshot, not just revision.
- **Canonical local & remote sources**:
  - Local Otter session files (`%APPDATA%\Otter\workspace.json` and `%LOCALAPPDATA%\OtterNative\workspace.json`, with legacy fallback to `%APPDATA%\com.yamiyu.hook\session.json`), reconciled live on Windows against visible `Otter.Native.Workspace`, `Otter.Native.Live`, and `Otter.Native.Tile` top-level windows (honoring DWM cloaking and `GetWindowDisplayAffinity` capture-protection flags so closed, moved, or newly pinned stickers reflect immediately before disk checkpointing).
  - **Directional ports & live wire detection**: `otter_canvas/ports.rs` and `otter_canvas/live_edges.rs` materialize left-input and right-output port anchors (`OtterCanvasPort`) and synthesize Bezier links from workspace `links`, node upstream metadata, and live Windows `Otter.Native.WorkspaceChrome` overlay inspection (`otter_live_chrome_links.rs` / `otter_live_chrome_curves.rs`), matching Otter's on-screen port strips and curves in real time.
  - Paired remote device canvas snapshots (`POST /v1/otter-sync/devices/{deviceId}/canvas`), active projections, and `loom.hook.workflow.sync` graphs (`hook-live` -> `latest.yaml` when at or ahead of on-disk `documentRevision`).
    The registry shares one immutable body per source (32 devices, 6 MiB each).
    Up to two derived views per source share a global 32 MiB estimated retention budget,
    separate from in-flight readers. File-backed preview candidates bypass this cache.
- **Preview security boundary**: `GET /v1/hook-bridge/canvas/nodes/{nodeId}/preview` resolves `nodeId` strictly against the daemon's active/target-scoped canvas document, canonicalizes local files under the session's `images/`/`clipboard_cache/` or Otter clipboard-cache roots (20 MiB cap, 128-byte data-URL header cap, traversal depth 64), and never fetches arbitrary remote HTTP(S) URLs.
- **Interactive actions**: supports pan, zoom (`5%..=600%`), Home-to-fit, minimap navigation, connected-component selection, saving to Loom workflows (`/v1/hook-bridge/canvas/workflows/*`), desktop `reference` instantiation, and exporting subgraphs into the Art creation wizard.

## 4. Workflow contract (`loom.workflow.v1`), hybrid relay, and child Art dependencies

Loom stores and executes Art and Otter workflows through `loom_workflow_store` and `loom_workflow_runtime`:

- **Bridge workflow synchronization**: Otter synchronizes live graphs via `loom.hook.workflow.sync`, updates node parameters via `loom.hook.workflow.node.update`, and instantiates graphs via `loom.hook.workflow.instantiate`.
- **Dynamic placement & intra-workflow terminal relay (`apps/daemon/src/terminal_relay.rs`)**: workflow nodes declare `local`, `server`, or `auto` placement. When a DAG spans server compute nodes (AI Gateway, MCP, Cloud API) and terminal-bound Otter nodes (screen capture, UI automation, local Arts), Loom dispatches terminal steps over WebSocket (`loom.hook.workflow.node.relay.request`) or authenticated HTTP polling (`POST /v1/otter/relay/register`, `GET /v1/otter/relay/pending`, `POST /v1/otter/relay/results`), enforcing active device-session ownership, topological `needs` / `${{ nodes.<id>.outputs.<port> }}` ordering, queue/payload caps, and fail-closed timeouts.
- **Packaged workflow child Art dependencies (`metadata.dependencies.arts`)**:
  - Inspected and installed dependency-first through the verified ZIP installer before parent activation; dependency cycles and mismatched `publisher/id` packages are rejected.
  - Parent lockfiles record each direct child as `kind: "art"` with its `publisher/id`, optional SemVer requirement, locked version, and canonical SHA-256 digest while keeping child packages in independent immutable roots (never auto-uninstalled when a parent is removed).
  - Compatible SemVer child upgrades that pass trust, signature, and digest checks support explicit rebinding; incompatible versions, tampering, revocation, or missing children fail closed.

## 5. Multi-device Otter Sync and workflow history archive

`apps/daemon/src/otter_sync.rs` tracks live workflow execution across up to 128 paired devices and persists a 200-entry workflow history archive (`<control-plane>/otter-sync/workflow-history.json`, 512 KiB max per workflow):

- `GET /v1/otter-sync/devices` & `POST /v1/otter-sync/devices/{deviceId}/state`: reads or updates live execution state (`idle`, `running`, `paused`, `failed`), active workflow/node IDs, and progress (device sessions can update only their own `deviceId`).
- `GET /v1/otter-sync/history` & `POST /v1/otter-sync/history/archive`: lists or archives reusable workflow snapshots (`201 Created`).
  Successful atomic writes seed a bounded in-memory metadata index without retaining
  workflow bodies. Independent reads still check all bytes with SHA-256. Only same-root
  requests already waiting before a successful read started may share its result;
  neither unchanged timestamps nor a time-to-live can validate an archive.
- `POST /v1/otter-sync/history/{entryId}/restore` & `DELETE /v1/otter-sync/history/{entryId}` (admin): restores an archived workflow into `WorkflowStore` (broadcasting a bridge update) or deletes the entry.

## 6. Direct projection, Otter display language, and Companion App Settings Hub

Live and Wall server WebSocket viewers borrow immutable frame bytes for one synchronous
write. Wall headers and timestamps remain per viewer. The worker drains control replies,
rechecks the viewer and source epoch, and writes the server frame under the existing
transport limits. A failed media write terminates the stream without appending a Close
frame to a partial payload. Socket completion does not attest to remote presentation.

### Joint acceptance with Otter

The local capability bridge is independent of device pairing. Check catalog,
installation, digest-bound permissions and current commands separately.
[Browser checks](NEURO_UI.md) cover the panel; the Otter checkout's
`scripts/tests/first-recognition.py` drives a disposable signed catalog and
local model against an isolated daemon. Never use production signing material.

The ignored Windows daemon tests use `OTTER_NATIVE_TEST_EXE`. By default they
run locally. For the explicitly authorized second-machine cases follow
`docs/development/JOINT_TESTING.md` in Otter, including its peer staging and
cleanup requirements. Only the test device port may be forwarded. Record
receiver pixels, revocation, source input release and per-device receipts;
a successful local run or sender status alone is not two-machine evidence.

### Otter image editing (optional, local daemon)

In **Settings → AI models → Otter images**, select the existing gateway slot and its model,
then explicitly grant image operations and the local client. The list check is not an edit.
Chat, Art or a console cookie does not grant permission to upload. A local gateway can forward
images to an internet provider. Do not copy its API key into Otter or a test receipt.

The local `/v1/ai/images/` namespace is independent of visual context and of chat:

- Management: `GET/PUT config` uses an expected configuration ID. `POST models` accepts a
  channel, not an arbitrary URL. Changing the destination suspends the grant persistently.
  Switching back to an old address or restarting the daemon does not reactivate it.
- Otter: `GET capabilities` advertises opt-in trials, not proof of model support.
  `POST submit` uses v1 JSON, request/configuration IDs, selected model, operation, instruction,
  redaction review state, a flattened PNG, ordered references and optionally a binary mask.
  Use the loopback manifest Bearer only after a local grant; registered devices require their
  own bindings, live authorization and privacy policy. Do not expose this service over LAN.
- `POST poll` and `POST cancel` take a version and request ID. Retry a read, not a submission
  of unknown outcome. Cancellation does not establish upstream cancellation. A single worker
  admits two outstanding jobs, retains at most 96 MiB of results and at most 256 records.
  An authorized cancellation arriving ahead of its submission reserves a bounded cancelled
  receipt, so the late request cannot start an upload. Result lifetime is 120 seconds;
  receipts are in memory for 15 minutes, not across restarts.
- Only the upload path receives a larger body allowance. Limits: up to four references,
  4096 pixels per side, 12 MiB per input PNG, 24 MiB aggregate input, 32 MiB output,
  256 MiB decoded. Masks use transparent pixels for the editable region. A returned group
  carries explicit roles, layer order, dimensions and per-image SHA-256. It is not a set of
  alternatives. Otter owns compositing, preview, adoption, history and offline persistence.

On Windows, run `python -I -B scripts/tests/run_otter_image_joint.py --daemon <absolute-loom-daemon.exe> --otter-test <absolute-otter-library-test.exe>`
with matching test builds for a disposable two-process contract test. It uses synthetic
images and a random-port fixture, **not** the user's saved credentials, :4200 or a real model.

### Otter visual context

`POST /v1/otter/mcp-visual-context` accepts `neuro.otter.mcp-visual-context.v1`
from the local administrator channel or an authenticated, nonce-bearing paired
device over pinned LAN TLS. Otter must obtain separate consent for each upload
and send a single irreversibly flattened RGBA PNG. Requests are limited to
16 MiB decoded PNG, 500 Unicode characters of intent, and 32 KiB optional
verified OCR text. The server validates raster dimensions and the PNG digest
before issuing a receipt with its own Loom ID and the `@otter:ctx_…` handle.

The daemon retains at most 32 entries and 128 MiB in memory, with no disk
history. Leases are 15 minutes, one hour, or first successful MCP read with a
15-minute upper bound. In **Settings → Loom → MCP**, create a token with the
separate **Otter visual inbox** (`otter:visual-context:read`) permission. Existing
`screen:read` grants do not acquire it. `otter_list_visual_contexts` returns
handles, dimensions, remaining time and short note previews, not pixels or OCR.
`otter_get_visual_context` returns standard MCP PNG and text content. Reading a
burn-on-read entry atomically consumes it; it cannot recall client-side copies.

- **Direct projection**: same-Loom, offline-peer, collaborative editing, and account-coordinated v2 projections follow [PROJECTION_PROTOCOL.md](../protocol/PROJECTION_PROTOCOL.md) and [QR_PROJECTION_V2.md](../protocol/QR_PROJECTION_V2.md). Cloud Relay transport remains unimplemented (`501 cloud_relay_transport_unavailable`).
- **Otter display language (`apps/daemon/src/otter_locale/`)**: Otter reports `POST /v1/otter/locale-report` every 2 s (`receiverId`, `receiverGeneration`, `language`, `revision`, `supportedLanguages`, 15 s active-receiver lease). Administrators switch an online Otter's UI language via `POST /v1/devices/{id}/locale-requests` (`202 Accepted`, 15 s TTL, `409` on revision/generation conflict).
- **Otter export watermark**: in **Settings → Otter → General**, select one paired-device ID to edit only that device, or select **All** and use **Save and broadcast**. Loom confirms the result per paired receiver; there is no separate this-PC editor or local fallback. See the [paired watermark contract](../protocol/OTTER_WATERMARK.md).
- **Otter interactions**: in **Settings → Otter → Interactions**, select one paired Otter to change its double-click action or enable forced redaction (off by default). **All** cannot submit changes. Loom waits for that receiver's matching receipt and policy readback. Upgrade both ends together: `neuro.otter.pin-interaction.v2` requires both `doubleClickAction` and `forceRedaction`; a missing switch is not an instruction to turn protection off.
  - With forced redaction on, Otter requires review before copying an AI image path or context bundle, pushing a visual context, or sending a one-time device snapshot. It omits OCR text and optional context or text-card data. Visible pixels still transfer; ordinary copies, saves and continuous projections are outside this setting. With it off, review is optional and AI bundles can include annotations, source details and current OCR.
  - Shortcuts are configured separately. `capture.freeze` freezes one frame before selection (default `Ctrl+Shift+1`); an explicit conflicting global binding takes priority over that default. The six-slot shortcut status report does not report freeze registration separately.
- **Companion App Settings Hub (`apps/daemon/src/companion_config.rs` & `crates/loom_configuration`)**:
  - `GET /v1/configuration/claims?app=<app>`: reports whether Loom manages `<app>` (`LOOM_MANAGED_CONFIG_APPS`, `LOOM_SETTINGS_BASE_URL`) so companion apps route settings buttons to Loom and block conflicting local writes.
  - `GET/PUT /v1/configuration/apps/{app}`: built-in app settings. The HTML editor saves the full document at `expected_revision`, including fields the form does not expose. It advances its local revision only on a matching success receipt; a stale page must reload rather than overwrite another writer.
  - `GET /v1/configuration/companion-apps`, `PUT /v1/configuration/companion-apps/{appId}/schema`, and `GET/PUT /v1/configuration/companion-apps/{appId}`: schema-driven `UiSection` registration and `expectedRevision`-guarded updates (256 KiB cap; `appId` `[a-z0-9_-]{1,64}` excluding `loom`/`gateway`).
