# Projection Protocol (Shared-Loom v1, Recipient Policies, Offline Peers, and Editing)

This specification defines Loom's direct device-to-device and peer-Loom image/annotation projection contracts: shared-Loom QR and targeted sticker delivery (`neuro.qr-projection.v1`), administrator recipient groups and policies (`/v1/projection-settings`), mutually pinned offline Loom peers (`loom.offline-peer.v1` / `loom.offline-transfer.v1`), and collaborative annotation editing (`neuro.projection-edit.v1`). For central account-coordinated v2 QR projection (`neuro.qr-projection.v2`), see [QR_PROJECTION_V2.md](QR_PROJECTION_V2.md).

## 1. Shared-Loom QR invitations and sticker delivery (`neuro.qr-projection.v1`)

Device A offers a continuously synchronized sticker or Art snapshot to Device B through a paired Loom hub (`protocol/schemas/qr-projection.v1.schema.json`). All `/v1/projections/*` routes are `POST`, require an approved, enabled, keyed `Device` session plus fresh `X-Loom-Device-Nonce` (rejecting administrator-only bearer tokens), and are included on the opt-in LAN HTTPS allowlist.

### Signed invitation envelope and bounds

- **QR payload**: carries only the signed `neuro.qr-projection.v1` envelope (`projectionId`, bounded HTTPS `serverOrigin`—or loopback HTTP in local verification—without paths/queries/credentials/redirects, source device/session/unit/revision, content kind/SHA-256 digest, `expiresAtMs` `<= 5` minutes while unaccepted, and one-time `nonce`), signed with the source's paired Ed25519 key over newline-separated fields. Pixels, credentials, and host paths never enter the QR code.
- **v1 wire signature**: join `protocol`, `projectionId`, `serverOrigin`, `source.deviceId`, `source.sessionId`, `source.unitId`, `source.revision`, `content.kind`, `content.digest`, `expiresAtMs`, `nonce` with LF, in order, as UTF-8 with no trailing LF. JSON `signature` is `{algorithm:"ed25519",keyId:<source.deviceId>,value:<unpadded base64url signature>}`. Unlike v2, no signature fields are part of the v1 signed bytes.
- **Payload & storage caps**: PNG `<= 4 MiB`, HTTP body `<= 6 MiB` (`1 MiB` for non-raster control calls), dimensions `<= 8192` per side / `16,777,216` pixels total, minimum `500 ms` between source updates, `<= 64` stored records / `48 MiB` globally, and `<= 8` records per source. Accepted links survive invitation expiry and daemon restarts; source or receiver `sessionEpoch` changes prevent re-enabling a device from reviving revoked links.

### Shared-Loom POST routes

| Route | Request / Semantics |
| --- | --- |
| `/v1/projections/create` | Validates PNG + signed envelope and stores the rendezvous record. Optional `targetDeviceId` atomically binds a paired receiver with active inbox presence (`awaiting_confirmation`); omitting `targetDeviceId` creates an untargeted QR invitation. |
| `/v1/projections/inspect` | Validates an unconsumed invitation after explicit user server confirmation and returns source identity plus bounded PNG preview. |
| `/v1/projections/accept` | Atomically binds `(receiverDeviceId, targetEpoch, receiverUnitId)` and returns the latest validated snapshot (idempotent retry for the exact bound receiver/epoch/unit only). |
| `/v1/projections/update` | Source-only compare-and-swap from `priorRevision` to `priorRevision + 1` with matching PNG digest (`>= 500 ms` cadence). |
| `/v1/projections/read` | Returns current revision, `delivery` (`null` or `{targetDeviceId,targetEpoch,status}`), optional `editing`, and `snapshot` (`null` when `knownRevision` is current). A rejected delivery returns `410 / projection_rejected`, not a successful snapshot. |
| `/v1/projections/unlink` | Terminates future updates while preserving the receiver's last formal content. |
| `/v1/projections/inbox` | Sets receiver presence (`confirm`, `auto`, or `disabled`; 30 s volatile TTL) and returns up to 64 metadata-only pending/unacknowledged invitations with authoritative `receivePolicy`. |
| `/v1/projections/targets` | Returns up to 64 active `shared_loom` receivers plus verified `offline_peer` directory entries, `settingsRevision`, expanded `groups`, and capability flags (`sharedLoom: true`, `offlinePeerDirectory: true`, `offlinePeers: true`, `officialAccount: false`, `officialRelay: false`). |
| `/v1/projections/receipt` | Epoch-bound receiver submits `displayed` (only after Otter save/sync barrier + visible non-zero image frame) or `rejected` (for pending invitations, returning `projection_rejected` to the sender). |

## 2. Administrator recipient groups and delivery policies (`/v1/projection-settings`)

Administrators manage target groups and per-receiver policies via `GET /v1/projection-settings` and `PUT /v1/projection-settings` (persisted atomically at `<control-plane>/projection-settings/settings.json` with exclusive writer lock; `256 KiB` cap, `<= 32` groups, `<= 64` rules, `<= 64` members/entries per list, guarded by `expectedRevision` -> `409 / projection_settings_revision_conflict`):

- **Scoping**: group members and rules bind `(optional peerId, deviceId)`—an unscoped local `deviceId` never matches a foreign peer's device, and `peerId` is taken strictly from authenticated pinned-peer transport.
- **Evaluation order**: matching `whitelist` (`devices` / `groups`) -> `auto`; else matching `blacklist` -> `reject`; else the receiver's general policy (`auto`, `confirm`, or `reject`; default `confirm`).
- **Enforcement**: checked on `/v1/projections/targets` (hiding rejected recipients), `create`, `inspect`, `accept`, and offline-peer offers/accepts (`projection_receiver_rejected`). Policy edits do not delete already accepted stickers or manufacture display receipts.

## 3. Offline pinned-key Loom peers (`/v1/projection-peers` & `/v1/offline-projections/*`)

Two Loom hubs on a LAN or private network can project across separate Loom domains without cloud accounts, public relays, or transitive trust (`<control-plane>/settings/offline-projection-peers.json`, `192 KiB` cap, `<= 16` peers, exclusive sibling lock):

### Peer administration and mutual connectivity probes

- `GET /v1/projection-peers`, `PUT /v1/projection-peers` (`expectedRevision` + `{ peerId: "loom-<sha256>", publicKey, name, origin, certificate?, enabled }`), and `DELETE /v1/projection-peers` (`expectedRevision`, `peerId`) are administrator-only (`409 / peer_revision_conflict` on stale revision). When the LAN HTTPS listener is active, `localConnection` exports `{ origin, certificate }` (public DER Base64 `<= 8192` bytes, never private keys).
- Operators can manage peers from the **Devices** workbench panel or `scripts/Invoke-LoomOfflinePeer.ps1` (`-Action Status | Trust | Probe | RasterCheck | Remove` with `SecureString` admin token).
- `POST /v1/projection-peers/probe` calls remote `POST /v1/projection-peer/handshake` (`loom.offline-peer.v1` Ed25519 request/response challenge, 30 s clock window, 128-nonce replay cache, 5 s timeout, zero redirects, `deliveryAvailable: false`).
- `POST /v1/projection-peers/raster-check` calls `POST /v1/projection-peer/raster-check` (`4 MiB` PNG / `6 MiB` JSON, 10 s timeout) to verify end-to-end PNG digest/dimension transport without delivering to Otter or retaining files (`retained: false`).

### Signed remote directory and cross-Loom delivery

- `POST /v1/projection-peer/catalog` signs `[devices, users, expiresAtMs, "loom.offline-transfer.v1"]` (`+5000 ms` TTL, 2 s peer timeout, `192 KiB` cap), exporting only local approved current-epoch Otter receivers (never transitive 2-hop peers). `/v1/projections/targets` surfaces them as `route: "offline_peer"` with composite `targetDeviceId`.
- Paired Otter devices invoke `POST /v1/offline-projections/{create,inbox,inspect,accept,read,update,receipt,unlink}` on their own Loom, which forwards authenticated payloads via `POST /v1/projection-peer/transfer` (`<= 64` records globally, `<= 8` per peer/source/direction). Source Loom owns revisions, receipts, and stop tombstones; any local peer trust edit increments the global trust revision and permanently invalidates prior cross-Loom transfers on that hub.

## 4. Collaborative annotation editing (`neuro.projection-edit.v1`)

Paired devices sharing an active v1 or offline projection can opt into synchronized vector annotation editing via `POST /v1/projections/edit` and `POST /v1/offline-projections/edit` (`projection-edits/`, `<= 64` sessions, `<= 8` projection bindings/session, `<= 256` objects including tombstones, `<= 256` op receipts/session, `16 KiB`/object, `256 KiB`/session, `8 MiB` aggregate):

- **Immutable raster basis & object model**: binds one source device, epoch, Unit, and frozen base PNG digest (`legacy` PNG updates while bound return `projection_edit_snapshot_locked`). Stores opaque validated Otter annotation objects (`rect`, `round-rect`, `ellipse`, `triangle`, `polygon`, `line`, `polyline`, `arrow`, `text`, `brush`, `highlighter`, `serial`).
- **Wire operations**: every body requires `operation` and `projectionId`. Unknown fields are rejected.

| `operation` | Additional fields | Effect |
| --- | --- | --- |
| `initialize` | `sessionId` (`edit:<32-hex>`), `expectedDigest`, `objects` (ID-to-object map) | Starts `one_way` at `revision:1`, `modeRevision:1`. |
| `attach` | `sessionId` | Binds another projection of the same source Unit and digest. |
| `read` | None | Reads the current editing document. |
| `mode` | `sessionId,opId,baseModeRevision,mode` | Source-only CAS; advances `revision` and `modeRevision`. Modes: `one_way`, `two_way`. |
| `apply` | `sessionId,opId,baseRevision,modeRevision,changes` | 1–32 `{objectId,value}` records (`null` deletes). Disjoint changes can merge; an object changed since `baseRevision` rejects the entire batch with `409 / projection_edit_object_conflict`. |
| `checkpoint` | `sessionId,expectedRevision` | Source-only CAS; advances `revision`, `modeRevision` and `checkpointRevision` to the same new value before clearing receipts and tombstones. |

Use the same `opId` for a retry of the same `mode` or `apply`, not for a different mutation. The document reports `schema:"neuro.projection-edit.v1"`, `sessionId`, `basis`, the three revision fields, `receiptCount`, `mode`, and `objects` keyed by ID with `{revision,value}`.
