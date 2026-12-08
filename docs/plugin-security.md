# Loom Plugin Security, Permissions, and Trust

## 1. Threat model and core controls

Plugin packages and remote stores are untrusted input. A package may attempt path traversal, archive collision, decompression exhaustion, publisher takeover, signature substitution, dependency confusion, remote binary swap, private-network access, output flooding, process-tree escape, rollback to a revoked version, credential disclosure, or source-tree modification.

Loom enforces the following controls across Framework, Art, Capability Plugin, and MCP server packages:

- **Publisher-qualified isolation**: `publisher/id` isolates packages that share a local ID; one publisher cannot replace or upgrade another publisher's installed package.
- **Ed25519 signing and SHA-256 pinning**: detached `signature.json` binds the canonical unpacked SHA-256 digest to `(publisherId, keyId)`. Store packages, framework installation records (`packageDigest`), and remote binaries require exact SHA-256 pins; revocation is checked on validation, readiness, rollback, and execution.
- **Safe archive extraction**: ZIP extraction rejects path traversal, absolute paths, backslashes on cross-platform packages, symlinks/reparse points, case-insensitive collisions, Windows reserved names/ADS, size/entry-count limits, and high compression ratios.
- **Immutable code vs. writable state**: package versions unpack into read-only `versions/<version>-<digest>/` directories with separate writable `state/`, `cache/`, and `outputs/` directories.
- **Atomic journals and tombstones**: activation journals commit only when the atomic installation record is written (restoring the previous activation on crash rather than synthesizing missing `packageDigest` authority). Uninstall uses same-parent tombstone renames recovered on startup.
- **Source immutability**: package installation, execution, upgrade, rollback, disablement, uninstall, and recovery operate strictly under the configured control-plane and evidence roots without modifying Loom or Otter source trees.
- **Redacted diagnostics**: `/v1/support-bundle` and credential/doctor APIs strip passwords, bearer/basic credentials, tokens, private keys, cookies, credential values, and URL userinfo/query/fragments while truncating oversized text.

## 2. Signing, trust store, and runtime trust policy

Generate keys, sign package directories, manage trust records, and validate with `loom-plugin`:

```powershell
.\loom-plugin.exe keygen .\publisher-key.json release-key-1
.\loom-plugin.exe sign .\package .\publisher-key.json publisher.example
.\loom-plugin.exe trust add .\plugin-trust.json publisher.example .\publisher-key.json
.\loom-plugin.exe validate .\package --trust-store .\plugin-trust.json
.\loom-plugin.exe trust revoke .\plugin-trust.json publisher.example release-key-1
```

Signing writes publisher metadata into the manifest and emits `signature.json` (`algorithm`, `keyId`, canonical SHA-256 digest, public key, and Ed25519 signature). Keep private keys outside published packages and releases.

Trust evaluation produces four valid states (`Unsigned`, `Verified`, `Trusted`, `Revoked`) and rejects malformed or invalid signatures as hard errors. Trust-store mutations write a create-new sibling temporary file, flush to disk, and atomically replace `plugin-trust.json` with owner-only permissions (`SYSTEM` retained on Windows; parent directory synced on Unix). Revoked keys fail validation, readiness, integrity checks, and rollback—including versions installed prior to revocation.

For a fresh control plane without `plugin-trust.json`, Loom can seed the
in-memory trust store with the `neuro.official` public key embedded at build
time. This neither writes policy nor grants permissions. An existing trust
store, including an explicit revocation or a store from which the publisher
was removed, remains authoritative. Never seed this key from AssetLibrary or
from a package signature. Use `loom-plugin trust official-pin` to inspect the
build's public pin; it exits nonzero if the pin is not enrolled.

### Runtime trust policy

The desktop workbench persists Art install policy in `plugin-trust.json` (`allow_unsigned`, `require_signed`, or `require_trusted`), while `LOOM_PLUGIN_TRUST_POLICY` acts as an operator override covering both Framework and Art enforcement:

```text
LOOM_PLUGIN_TRUST_POLICY=allow-unsigned   # local/development default
LOOM_PLUGIN_TRUST_POLICY=require-signed
LOOM_PLUGIN_TRUST_POLICY=require-trusted  # production recommendation
```

`allow-unsigned` permits unsigned local/development packages that use canonical v1 manifests and layouts; it never enables retired package layouts or legacy protocol aliases. Use both `.sha256` transport sidecars and Ed25519 publisher signatures in production.

## 3. Permission vocabulary and enforcement matrix

Framework manifests declare a structured `permissionPolicy`:

- `network.domains`: remote host allowlist for direct Art/tool HTTP calls (distinct from upstream CDN image URLs returned by MCP search tools).
- `network.allowLocalhost`: explicit opt-in (`false` by default) required before a Cloud Art, MCP image downloader, or host HTTP client may contact loopback endpoints.
- `network.allowPrivateNetworks`: explicit RFC1918/private-network opt-in.
- `cloudApi.timeoutMs`: default request deadline (30 s default, 600 s host ceiling).
- `filesystem.read` / `filesystem.write`: logical scopes (`inputs`, `packageResources`, `state`, `cache`, `outputs`).
- `process.spawn` / `process.maxProcesses`: descendant process declarations.
- `gpu` and `clipboard`: hardware/clipboard access declarations.
- `credentials`: named secrets requested from Loom's `CredentialStore`.

| Boundary | Runtime enforcement |
| --- | --- |
| Package & resource paths | Canonical containment inside the immutable package root |
| Cloud multipart uploads | Inline data URLs or remote URL text; local paths must resolve inside the Art package (control-plane state, caches, credentials, and temp roots grant no upload authority) |
| Cloud request templating | Percent-encoded endpoint substitutions with fixed-authority verification; header/JSON substitutions inserted into parsed templates |
| MCP image downloads | Governed by the tool's `allowLocalhost` / `allowPrivateNetworks` policy under a shared wall-clock budget and candidate cap |
| Framework admission | Rechecks persisted enabled flag, trust/revocation, permissions, dependency lockfile, and `packageDigest` before every dispatch (including persistent MCP host reuse; legacy records missing `packageDigest` fail closed until reinstalled) |
| Timeouts & stdio capture | Enforced on Windows and Bubblewrap-enabled Linux hosts with bounded stdout/stderr truncation |
| Memory & process count | Enforced via Windows Job Objects; declared/advisory on Linux PID namespaces |
| Tree termination | Suspended launch + kill-on-close Job Object on Windows; Bubblewrap PID namespace + pinned init `pidfd` on Linux (no unsafe process-group fallback) |
| Direct plugin OS access | Declared and audited in `audit` mode; rejected pre-launch when `LOOM_PLUGIN_PERMISSION_MODE=strict` |

`LOOM_PLUGIN_PERMISSION_MODE=audit` (default) allows launch while surfacing declared permissions in the workbench and `GET /v1/doctor/frameworks`. Setting `LOOM_PLUGIN_PERMISSION_MODE=strict` (or any unknown non-empty value, which fails closed as a configuration error) rejects packages requesting unenforceable direct network, arbitrary filesystem, GPU, or clipboard capabilities before self-test or execution.

## 4. Credential broker and secret storage

Credentials are stored by `(name, framework scope, Art scope)` and injected only when:

1. the manifest explicitly requests `name`;
2. stored framework and Art scopes match (when present); and
3. the credential has not expired.

List APIs expose only `name`, scope, expiration, and protection method; secret values are write-only and host environment secrets are never forwarded. Credential files and the loopback `loom.json` discovery manifest use create-new temporary files, atomic replacement, and owner-only ACLs:

- **Windows**: current-user DPAPI encryption plus owner/`SYSTEM` DACL.
- **Unix**: `0700` directory / `0600` file with `local-file-base64` reversible local storage (deployments requiring OS keyrings should inject secrets from an external secret manager).

## 5. Outbound peer and proxy binding

Loom's shared outbound HTTP client (`loom_security::network`) validates the exact DNS answer set used by the socket connector (including IPv4-mapped IPv6 addresses), rejecting empty, oversized, or mixed forbidden/allowed DNS responses fail-closed:

- Redirects and DNS results are revalidated at each hop; cloud metadata, private, link-local, loopback, and special-use IP ranges are blocked unless explicitly permitted by policy.
- HTTP/HTTPS proxy routes snapshot proxy/`NO_PROXY` rules per client, normalize IDNA hostnames, dial numeric `CONNECT IP:port` targets after policy validation, preserve original hostname SNI/TLS verification, and never fall back to direct connections on proxy failure.
- A client-owned loopback proxy adapter (ephemeral 256-bit credential, max 128 clients / 128 active connections globally, 16 connections per client, 256 KiB / 128-field request headers, 16 KiB / 64-field upstream `CONNECT` headers, 20 s connect deadline with 5 s non-final DNS candidate cap, 60 s idle/write deadline, 15 min tunnel ceiling) backs both Rust `reqwest` streams and the Windows `.NET` native image download helper (`IWebProxy` pinned to loopback).

## 6. OS isolation boundary

Windows launches managed children suspended, assigns a kill-on-close Job Object, and resumes the verified single primary thread (killing and reaping on any assignment failure). Linux requires Bubblewrap user/PID namespaces with a pinned namespace-init `pidfd` (see [runtime security boundaries](RUNTIME_SECURITY.md#3-linux-managed-process-containment)).

These mechanisms guarantee process-tree lifetime containment, bounded pipes, and Windows Job Object memory/process caps—not a full AppContainer, restricted-token filesystem broker, or `seccomp` sandbox. Production deployments should set `LOOM_PLUGIN_TRUST_POLICY=require-trusted`, prefer narrow Art-scoped credentials and brokered Cloud API/MCP network paths, review permission expansions on upgrade, and isolate untrusted third-party binaries in a dedicated OS account or VM.
