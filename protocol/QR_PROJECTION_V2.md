# Platform Account Login (`neuro.loom-account.v1`) and QR Projection v2 (`neuro.qr-projection.v2`)

This specification defines Neuro Platform device-key login (`neuro.loom-account.v1`) and central account-coordinated peer-to-peer QR projection (`neuro.qr-projection.v2`). Note that Platform projection-device login (`/v1/account/*`) is separate from NAccount OAuth PKCE (`/v1/naccount/*`, documented in [ASSET_LIBRARY_INTEGRATION.md](../docs/ASSET_LIBRARY_INTEGRATION.md)), and `v2` projections do not interoperate with or downgrade to shared-Loom `v1` projections ([PROJECTION_PROTOCOL.md](PROJECTION_PROTOCOL.md)).

## 1. Platform device-key login (`neuro.loom-account.v1`)

Loom owns the local account session and an isolated Ed25519 device key persisted via Windows current-user DPAPI under `<control-plane>/account-login` (non-Windows hosts fail closed until an OS-backed store is provided). Otter, Art runtimes, and WebViews never receive the private key or PKCE verifier.

### Browser authorization and Public Platform BFF

1. Administrator calls `POST /v1/account/start` (`{ origin, deviceName }`). Loom generates a 32-byte `requestId` (64 lowercase hex), an ASCII PKCE verifier (`codeChallenge` = unpadded base64url SHA-256), and a fresh Ed25519 keypair (10-minute pending TTL), then opens `<origin>/loom/authorize` after re-verifying the pending request ID, HTTPS origin (or explicit loopback HTTP in isolated dev), and fixed query parameters (`requestId`, `codeChallenge`, standard Base64 `publicKey`, `deviceName` `<= 80` UTF-16 units, `expiresAtMs`).
2. Platform verifies its Web session, displays the account, `deviceName`, and first 16 hex chars of `SHA-256(publicKey)`, and records explicit CSRF-protected approval.
3. Administrator UI polls `POST /v1/account/poll` (`{ requestId }`, `<= 1` poll per 5 s, 8 s outbound timeout, 4 KiB request / 16 KiB `no-store` response cap, zero redirects) against Platform's BFF:

| Platform BFF Route | Signed Message (`LF`-joined, no trailing `LF`) | Result |
| --- | --- | --- |
| `POST /api/loom/account/exchange` | `neuro.loom-account.v1\nexchange\n<requestId>\n<codeChallenge>` | `pending` or `signed_in` + `session` (`deviceId`, `accountId`, `username`, `deviceName`, `publicKey`, `expiresAtMs`) |
| `POST /api/loom/account/status` | `neuro.loom-account.v1\nstatus\n<deviceId>\n<timestampMs>\n<nonce>` | `signed_in` + `session` |
| `POST /api/loom/account/revoke` | `neuro.loom-account.v1\nrevoke\n<deviceId>\n<timestampMs>\n<nonce>` | `signed_out` |

Platform enforces a 60-second clock window, atomic nonce consumption, `<= 8` unexpired grants and `<= 16` authorized devices per account, `<= 60` status/revoke proofs per minute per device, and a 30-day session lifetime without bearer refresh tokens. Local admin routes `POST /v1/account/{start,status,poll,refresh,logout}` reject Otter `Device` credentials; `logout` closes active v2 projection networking, attempts remote revocation, and deletes local credentials.

## 2. Central QR Projection v2 coordination (`/api/loom/projections`)

Both participating Loom hubs must belong to the same Platform account. Platform coordinates invitation metadata, receiver bindings, revision CAS, and short-lived Iroh endpoint presence without storing or relaying plaintext images:

- **Signed BFF envelope**: `POST /api/loom/projections` (`<= 12 KiB` `payload` JSON string, `<= 16 KiB` total HTTP body, `240` proofs/minute/device) signs:
  ```text
  neuro.loom-account.v1
  projection
  <deviceId>
  <timestampMs>
  <nonce>
  <lowercase hex SHA-256 of payload UTF-8 bytes>
  ```
- **Signed QR invitation (`hook://projection/v2#`)**: join the following values in order with LF, encode as UTF-8, and do **not** append a trailing LF: `protocol`, `projectionId`, `serverOrigin`, `source.deviceId`, `source.accountId`, `source.publicKey`, `source.sessionId`, `source.unitId`, `source.revision`, `content.kind`, `content.digest`, `expiresAtMs`, `nonce`, `signature.algorithm`, `signature.keyId`. Use decimal integers; `protocol` is `neuro.qr-projection.v2`, initial revision is `1`, and the invitation lasts up to five minutes.
- The JSON signature object is `{algorithm:"ed25519",keyId:<source.deviceId>,value:<unpadded base64url signature>}`. `source.publicKey` uses standard Base64. Do not sign the JSON or include `signature.value` in the signed bytes. The separate BFF proof above also has no trailing LF, but its `signature` uses standard Base64.
- **Central operations (`kind`)**:
  - `configuration`: returns trusted relay policy (`LOOM_PROJECTION_PUBLIC_ORIGIN` and up to 4 HTTPS `LOOM_PROJECTION_RELAY_URLS`; `503 / projection_not_configured` if unset, with no implicit public relay default).
  - `create`, `inspect`, `accept` (`confirmed=true`), `publish` (source CAS on `priorRevision -> revision` + `digest`), `read`, `unlink` (retains tombstone until source 30-day session expiry, `<= 64` records per account).
  - `sync` (15 s cadence, 45 s presence TTL, `<= 256 KiB` response cap): advertises `endpoint` (`endpointId` = 32-byte lowercase hex public key, `<= 8` non-multicast/non-unspecified `{ip,port}` pairs, optional policy-approved `relayUrl`) and returns bounded association views.
  - `peer`: authorizes an incoming peer's actual QUIC TLS public key for an unaccepted preview or accepted projection (30 s max authorization lease).

## 3. Local `/v1/projections/v2/*` routes and Iroh image transfer

Paired Otter devices call `POST /v1/projections/v2/{context,create,inspect,accept,update,read,unlink}` on their own Loom (`6 MiB` HTTP body cap on `create`/`update`, `4 MiB` PNG / `8192` px per axis / `16,777,216` total pixels; strict `kind` matching final path segment; `48 MiB` PNG / `64`-entry / `8`-active-source local store):

- **Account generation lifecycle**: Loom reconciles account state every 5 s, binding one Iroh `1.2.0` QUIC endpoint (using the Loom account Ed25519 key, public address lookup and UPnP/port-mapping disabled) per `(origin, accountId, deviceId, publicKey)` generation.
- **Authenticated peer stream (`neuro/qr-projection/2`)**: transfers run directly over UDP or Platform-supplied encrypted relay (`transport`: `direct`, `relay`, `reconnecting`, or `offline`; relays never decrypt application streams). Sources verify the peer's QUIC TLS public key via central `peer` lease before serving PNG bytes (`15 s` transfer deadline, `<= 4` concurrent incoming handlers, per-projection cancellation on `unlink` or lease expiry), and receivers independently re-verify PNG dimensions and SHA-256 digest before publishing to Otter.
