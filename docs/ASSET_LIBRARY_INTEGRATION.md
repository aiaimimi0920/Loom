# AssetLibrary (Trove), NAccount, Hosted Accounts, and Download Engine

Loom integrates with **NAccount** (`https://auth.aiaimimi.com`), the **AssetLibrary / Trove** cloud catalog (`https://assetlibrary.aiaimimi.com`), unified local/cloud **Hosted Accounts** (`apps/daemon/src/hosted_accounts/`), and Loom's local multi-kind package store (`loom-art-store` and `GET /v1/store/catalog`). Cloud authentication tokens and download tickets stay inside `loom-daemon`. Vault lists return summaries; an explicit administrator `reveal` returns plaintext secret fields to that caller.

## 1. NAccount OAuth PKCE authentication (`/v1/naccount/*`)

NAccount user authentication is separate from Neuro Platform QR-projection device keys (`/v1/account/*` in [QR_PROJECTION_V2.md](../protocol/QR_PROJECTION_V2.md)):

- **OIDC issuer & client**: `https://auth.aiaimimi.com` with public PKCE client `Loom Desktop` (`LOOM_NACCOUNT_CLIENT_ID` overrides only when registered for the same loopback callback and accepted by AssetLibrary).
- **Loopback callback**: `GET http://127.0.0.1:8765/v1/naccount/callback`. Starting login when `loom-daemon` is not bound to `http://127.0.0.1:8765` fails closed with `409 / naccount_callback_port_required`. Cross-site top-level browser OAuth redirects (`Sec-Fetch-Site: cross-site`) are admitted solely on this exact GET callback route for PKCE `state`/`code` verification.
- **Identity and session**: Loom uses issuer-bound discovery, Authorization Code + `S256` PKCE (`openid profile offline_access`, 10-minute transaction), verifies the `RS256` ID token against the issuer’s JWKS and requires matching `sub` from userinfo. Tokens remain under `<control-plane>/naccount-login` via `CredentialStore` (DPAPI on Windows). Old transactions and sessions cannot be used; sign in again rather than linking by email. `https://account.aiaimimi.com/` is the user-facing account center, never a token destination.
- **Refresh and sign-out**: Administrator POST routes `/v1/naccount/{status,start,refresh,logout}` manage the Loom session. A refresh response without a new refresh token retains the original. Logout clears local credentials and cancels session downloads; upstream revocation is best effort (`remoteRevoked`). It does not sign the system browser out of NAccount SSO.

## 2. Unified Hosted Accounts vault and MCP credential broker (`/v1/hosted-accounts/*`)

`apps/daemon/src/hosted_accounts/` provides a unified third-party account and API-key vault backing the **Account** workspace and MCP/Art credential bindings across local DPAPI storage (`<control-plane>/hosted-accounts`) and NAccount cloud sync:

| Admin POST Route | Request Body | Behavior |
| --- | --- | --- |
| `/v1/hosted-accounts/list` | `{}` | Merges local vault entries with signed-in NAccount cloud entries (`accounts`, `cloudSignedIn`, `cloudWarning`), sorted by `updatedAt`. |
| `/v1/hosted-accounts/upsert` | `{ id?, provider, label, source: "local\|cloud", aiPolicy, secrets, ... }` | Creates or updates a local (`CredentialStore`) or cloud-synced account entry (`401 / naccount_login_required` if `cloud` while signed out). |
| `/v1/hosted-accounts/reveal` | `{ id, source }` | Explicitly reveals secret fields for an administrator action (`404 / hosted_account_not_found` if absent). |
| `/v1/hosted-accounts/delete` | `{ id, source }` | Removes the local or cloud entry and clears any in-memory AI session approval for `id`. |
| `/v1/hosted-accounts/sync` | `{ id }` or `{ all: true }` | Requires sign-in and **migrates** the selected local entries to NAccount. Only IDs acknowledged in upstream `syncedIds` are removed locally; this is not a backup. |
| `/v1/hosted-accounts/approve` | `{ id, approved }` | Grants or revokes session-scoped AI/MCP consumption approval when `aiPolicy` requires explicit confirmation. |

## 3. Trove / AssetLibrary store, downloads, and native installation (`/v1/asset-library/*`)

Both the **MCP** and **Art** workbench store views query AssetLibrary (`https://assetlibrary.aiaimimi.com`) through administrator-authenticated `/v1/asset-library/*` POST routes (4 KiB JSON request cap, 256 KiB upstream response cap, 15-second timeout, zero redirects):

| Local POST Route | Request Fields | Upstream / Runtime Behavior |
| --- | --- | --- |
| `/v1/asset-library/catalog` | `{ after?, kind?, section?, space?, q?, latest?, resourceId? }` | Queries public `GET /v1/catalog` (`limit=20`, `kind` in `art\|capability\|application\|mcp`, `section` in `applications\|loom\|assets`, `space` in `general\|loom\|otter\|framelab`, `latest=1` deduplication). |
| `/v1/asset-library/library` | `{ after?, kind?, section?, space?, q?, latest?, resourceId? }` | Queries entitled `GET /v1/me/library` items for the signed-in NAccount user. |
| `/v1/asset-library/resources` | `{ after? }` | Queries signed-in author `GET /v1/me/resources` (`nextCursor` pagination). |
| `/v1/asset-library/create` | `{ operationId, kind: "art\|capability\|application\|mcp", title }` | Creates upstream resource metadata via `POST /v1/resources` with `Idempotency-Key`. |
| `/v1/asset-library/download` | `{ publicationId, taskId? }` | Resolves publication metadata, obtains a short-lived ticket, and downloads verified bytes into `<control-plane>/asset-library-downloads`. |
| `/v1/asset-library/download-control` | `{ taskId, action: "status\|pause\|resume\|cancel" }` | Inspects or controls active downloads (up to 8 concurrent tasks per daemon/session). |
| `/v1/asset-library/install` | `{ publicationId, kind: "art\|capability\|mcp", sha256, taskId? }` | Re-queries publication metadata, verifies `loom-{kind}-zip-*` format and SHA-256, downloads, re-verifies on disk, and invokes Loom's native installer. |

### Native installation invariants

- `/v1/asset-library/install` never accepts caller-supplied local file paths, `bundledCatalog` flags, automatic permission grants, or automatic plugin activation. Cloud scan status never substitutes for publisher trust, Ed25519 signature checks, framework readiness, or host permission approval:
  - **Arts** install via `install_art` with an empty bundled-allowlist and broadcast updated `loom.hook.v1` capabilities.
  - **Capabilities** unpack into `<control-plane>/capabilities/<publisher>/<id>/` without auto-enabling or bypassing digest-bound permission grants.
  - **MCP server packages** install via `install_mcp_server_package`, preserving existing server-scoped `CredentialStore` bindings and enabled state across upgrades while rolling back `active` pointers atomically if validation fails.
- Standard `art`, `capability`, and `mcp` archives enforce an 8 MiB payload cap and 75-second transfer deadline; `application-large-zip-format-v1` archives allow up to 96,000,000 bytes with chunked SHA-256 verification for standalone portable software downloads (never performing live self-replacement of a running Loom process).
- An Art signed by a locally trusted publisher can request missing `metadata.dependencies.arts`, `metadata.dependencies.mcpServers`, and `metadata.dependencies.capabilities`. Capability entries are `{ "id": "publisher/package", "version": "^1.0" }`. Loom queries `/v1/catalog/loom-packages` for the exact kind and qualified identity, selects the highest compatible SemVer within bounded pagination, and rejects ambiguous versions. Art references currently specify identity only and select the highest stable version if not installed. The actual archive must match the selected version and identity and have a locally trusted signature. Catalog `signed` metadata never authorizes installation.
- An AssetLibrary Art claiming the `neuro.official` publisher cannot fall back to legacy installation without a trusted signature. Fresh-install trust must be set by Loom's release distribution, not by accepting a key advertised by a package or the store.
- Prerequisites are installed before parents record exact identities, versions and digests. The download walk rejects Art cycles and caps an installation at eight Art levels and 32 declared dependency edges. Installed Art and MCP prerequisites must already be enabled and trusted. Missing MCPs are installed without binding credentials. Capability packages are installed disabled; reuse can include an already staged version, without granting permissions or enabling it. An incompatible or damaged installation is not replaced. Existing Capability Plugin permission and activation rules still control execution. If a later step fails, successfully installed dependencies remain available for retry.
- The signed Art's framework declaration must match its execution framework. For a missing first-party Windows x64 framework, Loom downloads the fixed `GET /v1/catalog/loom-frameworks/windows-x64/{id}.zip` asset. Only `process`, `mcp`, `cloud_api` and `workflow` exist on this route. The transfer requires an exact bounded ZIP body (32 MiB cap), and the registry requires the active trusted publisher key and a compatible manifest version. A short official framework name on an official Art cannot bind to a different publisher's framework. An unknown, disabled, ambiguous or incompatible dependency is not silently replaced.
- Windows x64 Arts that pin `neuro.official/stock-api =2.9.0` fetch its self-contained MCP bundle from `GET /v1/catalog/loom-mcp-runtimes/windows-x64/stock-api/2.9.0.zip` (40 MiB cap). This one release artifact carries the pinned Node runtime and still uses the trusted MCP dependency installer. There is no generic large-upload exception for MCP, no caller-selected URL, and no new permission or credential grant. Assets are installed only after signature, exact qualified identity and exact version verification.

## 4. Download engine and GPL corresponding-source rules

`apps/daemon/src/asset_library/` selects a platform-appropriate in-process downloader mediated by a short-lived loopback ticket relay (`aria2_relay.rs`):

1. **Windows x64 in-process `libaria2` (`aria2_native.rs`)**: loads `runtime/download-engine/loom_aria2.dll` (`native/libaria2/bridge.cpp` over `aria2` `1.37.0` with Windows Schannel TLS; BitTorrent, Metalink, WebSocket, NLS, and post-download hooks disabled) only after verifying its absolute path, regular-file status, byte length, and pinned SHA-256 in `security/libaria2-runtime.json` while holding a share-read file lock. No `aria2c.exe` child process or JSON-RPC port is spawned.
2. **Linux and portable fallback (`aria2_portable.rs`)**: uses a bounded in-process `reqwest` downloader with `Range`/`If-Range` resume, zero redirects, no `.netrc` or proxy auto-discovery, and identical length + SHA-256 verification before atomic file handoff.

Because `aria2` is licensed under `GPL-2.0-or-later`, the combined Windows distribution bundling `loom_aria2.dll` is distributed under GPL-3.0 with [complete corresponding source](WINDOWS_CORRESPONDING_SOURCE.md). Loom's own source remains dual-licensed under `MIT OR Apache-2.0`. The pinned DLL approval in `security/libaria2-runtime.json` is necessary but does not replace the source archive or other [release gates](release-provenance.md).

## 5. Local unified store (`GET /v1/store/catalog`) and ZIP path rules

- `GET /v1/store/catalog` (admin-authenticated) returns `hostPlatform`, `supportedPlatforms`, `installed` (`arts`, `capabilities`, `mcpServers`), and optional `remote` catalog items fetched from `LOOM_ART_STORE_URL` (`loom-art-store`, no implicit remote default).
- AssetLibrary preflight and Linux hosts reject backslashes in ZIP entry names (`ZIP_PATH_INVALID`). Repository builders (`scripts/NativePackageArchive.ps1`, `scripts/Build-LoomSampleArtPackages.ps1`) write file-only forward-slash (`/`) entries after Ed25519 signing, verified by `scripts/tests/Test-NativePackageArchive.ps1`.

## 6. Reserved NAccount Cloud Relay (`/v1/cloud-relay/*`)

Internet three-tier relay transport is not implemented. `apps/daemon/src/cloud_relay.rs` persists configuration (`GET /v1/cloud-relay/status`, `PUT /v1/cloud-relay/config` -> `settings/cloud-relay.json` with `transportAvailable: false` and `active: false`), while `POST /v1/cloud-relay/projection/send` and `GET /v1/cloud-relay/projection/inbox` return `501 cloud_relay_transport_unavailable` (`relayed: false`). `POST /v1/cloud-relay/mcp` validates NAccount/share-token readiness and dispatches locally inside the same daemon rather than opening a remote tunnel.
