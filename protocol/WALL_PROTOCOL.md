# Interactive Tile Wall Protocol (`loom.wall.v1`)

`loom.wall.v1` defines physical display endpoint registration, multi-screen wall geometry, immutable image/Live/Surface placement, freeze/blackout presentation controls, physical screen identification, scheduled scene timing, `loom.wall.media.v1` (`NLWM`) streaming, and endpoint-scoped Live/Surface input routing.

## 1. Ownership, schemas, and LAN boundary

- **Split of authority**: `loom-daemon` owns endpoint catalog persistence (`<control-plane>/walls/walls.json`), CAS layout revisions, presenter leases, media fanout, and input/Surface authorization (`apps/daemon/src/wall_*.rs` and `runtime/wall_*.rs`). Paired Otter terminals enumerate physical monitors, hold presenter leases, decode `NLWM`/image/Surface views, and forward local pointer/wheel/key input. The workbench **Devices** view unifies individual displays and multi-display walls as **Virtual Screens** (`apps/desktop/src/services/virtualScreens.ts`).
- **Strict JSON Schemas**: [wall.v1.schema.json](schemas/wall.v1.schema.json), [wall-presentation.v1.schema.json](schemas/wall-presentation.v1.schema.json), [wall-identification.v1.schema.json](schemas/wall-identification.v1.schema.json), and [wall-timing.v1.schema.json](schemas/wall-timing.v1.schema.json). All Wall v1 objects reject unknown fields and enum values fail-closed; daemon, management UI, and terminals upgrade together.
- **LAN HTTPS allowlist (`lan_http_wall`)**: exposes only paired-device `GET /v1/walls/state`, endpoint `register`/`connect`/`heartbeat`/`disconnect`/`identify/report`, `POST /v1/walls/images/read`, `GET /v1/walls/live/media`, `/v1/walls/control/*`, `/v1/walls/input`, and `/v1/walls/surfaces/*`. Administrator layout/presentation/identify mutation routes stay restricted to local/admin management channels.

## 2. Geometry, projection, and hit-testing

- **Coordinates & limits**: logical wall coordinates use finite IEEE-754 `f64` top-left origin (`x` right, `y` down, negative origins permitted, coordinates within `[-1_000_000, 1_000_000]`, extents `>= 1/65536`, half-open `[left, right) x [top, bottom)` containment). Endpoints declare pixel dimensions `1..=16_384` per axis, `>= 1` render mode (`raw_bgra`, `h264`, `image`, `surface_v1`), `0+` input capabilities (`pointer`, `wheel`, `keyboard`, `text`, `touch`, `pen`), optional `display: { name, canIdentify }`, and optional `scheduledPresentation: bool`. Layouts allow up to **64** non-overlapping tiles and **256** placements (`sourceCrop` inside `[0, 1] x [0, 1]`), with catalog limits of **256** endpoints, **64** walls, and **8 MiB** JSON (`writer.lock` + atomic private replacement).
- **Rotation & pixel-center inversion**: `rotation` (`deg0`, `deg90`, `deg180`, `deg270`) maps native pixel center `(u = (x + 0.5)/pixelWidth, v = (y + 0.5)/pixelHeight)` into `tile.rect` and then into `placement` / `sourceCrop`. Rendering computes `outputQuad` (`top-left`, `top-right`, `bottom-right`, `bottom-left` in normalized native coordinates) in ascending `(zIndex, ASCII placementId)` order; hit-testing selects the topmost containing placement (noninteractive foregrounds block click-through). Golden geometry vectors live in [wall-geometry.v1.json](fixtures/wall-geometry.v1.json).

## 3. Control-plane HTTP routes, leases, presentation modes, and identification

JSON mutation bodies are capped at `512 KiB`; paired-device calls require `Authorization: Device <token>` + fresh `X-Loom-Device-Nonce`.

| Method & Path | Authority | Behavior |
| --- | --- | --- |
| `GET /v1/walls/state` | Admin or Device | Returns `{ protocolVersion, revision, endpoints, layouts, presentations?, timing }` (devices see own endpoints + member walls). |
| `POST /v1/walls/endpoints/{register,remove}` | Admin or owner Device | Registers/updates or removes `(deviceId, outputId)` under global `baseRevision` CAS (one wall max per endpoint). |
| `PUT /v1/walls/layouts` & `POST /v1/walls/layouts/remove` | Admin | Commits `layout` (`layout.revision == baseRevision + 1`, optional `activationDelayMs` `0..=10000`) or removes `wallId`. |
| `PUT /v1/walls/presentation` | Admin | Sets `mode` (`running`, `frozen`, `black`) under `baseRevision` CAS; `frozen`/`black` prune active Live controllers and reject new Live/Art input with `wall_presentation_paused`; returning to `running` increments layout revision and clears `appliedRevision`. |
| `POST /v1/walls/endpoints/identify` & `.../identify/report` | Admin / lease owner | Starts a volatile 10 s on-screen marker (`requestId`, `remainingMs`, pausing endpoint input with `wall_endpoint_identifying` without mutating storage) and records presenter `applied` / `dismissed` outcome. |
| `POST /v1/walls/connect`, `heartbeat`, `disconnect` | Owner Device (+ lease) | Issues a 15,000 ms exclusive `leaseId`, renews monotonic presence with strictly increasing `sequence` (`appliedRevision`, optional `presentation` and `scene` receipts), or releases the lease. |
| `POST /v1/walls/images/read` | Active presenter Device | Reads a `sha256:<64-hex>` raster (`PNG`, `JPEG`, `WebP`, `BMP`, first-frame `GIF`, `application/x-neuro-rgba8`) referenced by the endpoint's current wall layout (imported via `POST /v1/surfaces/resources`, retained across GC while referenced). |

## 4. Scheduled scene timing and `loom.wall.media.v1` (`NLWM`) streaming

- **Boot clock & scene activation**: `timing` reports a boot-scoped monotonic `clockId`, `serverTimeMs`, and per-wall `{ wallId, revision, preparedAtMs, activateAtMs }`. Terminals estimate server time from the lowest-RTT sample (`<= 8` samples, RTT `<= 1000 ms`, 15 s expiry), preload visible assets hidden, activate when `estimatedServerTime - uncertainty >= activateAtMs`, and select Live frames at `target = estimatedServerTime - uncertainty - 80 ms`.
- **WebSocket media**: `GET /v1/walls/live/media?endpointId=<id>&leaseId=<lease>&sessionId=<session>&revision=<layoutRevision>&format=raw_bgra`. Send the Device authorization and fresh nonce plus a standard WebSocket handshake with `Sec-WebSocket-Protocol: loom.wall.media.v1`. The daemon returns `101` only after verifying the active presenter lease, current layout revision, tile intersection, and source freshness. Media formats:
  - `format=raw_bgra`: unscaled BGRA (`<= 16 MiB` payload, default 30 fps, `maxFps` `1..=60`).
  - `format=png`: aspect-preserving downscaled RGB8 PNG (default `<= 640x360` @ 10 fps, max `1280x720` / `4 MiB`). Each immutable source frame caches up to 4 `(maxWidth, maxHeight)` `Arc` PNG payloads (`<= 2` concurrent encoders, `32 MiB` cache cap) while verifying per-viewer authorization independently.
- **80-byte big-endian `NLWM` header** ([wall-media.v1.json](fixtures/wall-media.v1.json)): magic `NLWM` + version `1` + keyframe `1` + header length `80` (`0..8`), `epoch` (`8..16`), `frameId` (`16..24`), source capture/encode ms (`24..40`), `width`/`height` (`40..48`), `droppedFrames`/`payloadLen` (`48..56`), `color=1` / `codec=1(BGRA)|2(PNG)` (`56..58`), 6 zero reserved bytes (`58..64`), common daemon receive ms (`64..72`), and per-viewer send ms (`72..80`), followed by payload bytes.

## 5. Endpoint Live input and ephemeral Surface views

- **Endpoint Live input (`4 KiB` cap)**:
  - `POST /v1/walls/control/{acquire,renew,release}`: grants or manages a 4,000 ms `controlId` (`binding = { endpointId, leaseId, revision }`, `pixel`, `pointerId`) when hit-testing selects an interactive Live placement and no other viewer/endpoint holds the source's single controller slot (`409` on contention).
  - `POST /v1/walls/input`: forwards consecutive `sequence` events (`move`, `button`, `wheel` `<= 1200`, `key` `1..=254` with `<= 32` held keys) into the Live source stream; layout changes, source disconnects, revocation, or pointer-leave release held keys/buttons automatically.
- **Wall Surface views (`/v1/walls/surfaces/{open,state,image,event,confirmation,cancel,close}`)**:
  - Creates ephemeral endpoint-bound declarative `loom.surface.v1` views (`<= 128` globally, `<= 4` per endpoint, viewport `<= 4096` per axis, `resourceLeases: []` with images fetched via `/v1/walls/surfaces/image`, `<= 64` retained action acks per view, sanitized `wall_surface_action_failed` error code). Independent Surface instances require a single unambiguous mounted source view; closing a wall view discards unapproved confirmations without deleting source instances or cancelling already accepted Art runs.

Verify Wall store, HTTP, input, Surface, and media contracts with:

```powershell
.\scripts\Invoke-LoomFastCheck.ps1 -Scope wall
```
