# Loom Gateway Integration

Loom's AI model center routes requests from `/v1/ai/*`, `ai.chat.v1`, and
`model-broker.v1` to a managed GGUF model, an external IP-loopback service,
or an OpenAI-compatible network Gateway such as Neuro Gateway.

Gateway remains the owner of hosted-provider routing, credential selection and
refresh, model/provider implementation, browser-worker execution, request auditing,
and quota/health policy. Loom owns local configuration persistence, CredentialStore
token isolation, request validation, local run evidence, and bounded daemon request
scheduling.

## Configuration

Use **Settings → AI models** or the administrator routes below. Changes apply
without restarting Loom. Routing is stored in
`<control-plane-root>/settings/ai-model-routing.json`; Gateway settings are
stored in `settings/ai-gateway.json`. Loom stores the network bearer token as
`bearer-token` in CredentialStore's `neuro.official/ai-gateway` scope. The token
does not appear in status responses, the routing file, or package environments.

| Default route | Behavior |
| --- | --- |
| `local` | Use only the selected GGUF or external IP-loopback backend. Failure does not send anything to the network Gateway. |
| `gateway` | Use only the network Gateway. Saving this mode stops the managed local process. |
| `auto` | Try configured local inference first, with one network Gateway fallback on failure. With no available managed model/runtime or configured external endpoint, go directly to the configured Gateway. |

Broker requests with explicit `providerMode: "local"` or `"gateway"` override
the default; `"auto"` and omitted values follow it. The default applies when a
request is admitted; changing it does not recall uploads already admitted. An
in-flight `auto` request cannot newly fall back across a switch to `local`,
even if the operator switches back before the local attempt finishes.
Local-only cold start and inference share a budget of up to 60 seconds. In
`auto`, the local attempt uses up to 35 seconds and the fallback up to 25.

Before persistent routing is saved, the existing `LOOM_TRANSLATION_MODE` and
`LOOM_LOCAL_TRANSLATION_*` settings remain startup fallbacks. Without an explicit
legacy mode, Loom defaults to `auto` if a legacy local origin is provided and
to `gateway` otherwise. Before a Gateway configuration is saved, the following
environment variables remain fallbacks:

| Environment variable | Meaning |
| --- | --- |
| `LOOM_GATEWAY_MODEL` | Default model or alias passed to Gateway when a caller omits `model`. Enables env-configured Gateway mode when paired with `LOOM_GATEWAY_BASE_URL`. |
| `LOOM_GATEWAY_BASE_URL` | Gateway origin (`http://` or `https://`). Defaults to `http://127.0.0.1:4200` when `LOOM_GATEWAY_MODEL` is set. |
| `LOOM_GATEWAY_TOKEN` | Optional bearer token sent only in the outbound HTTP `Authorization` header. |
| `LOOM_GATEWAY_TIMEOUT_SECS` | Blocking request timeout, default 60 seconds, bounded to 1 through 300. |

### Managed model files and runtime

- Copy a trusted `.gguf` to `<control-plane-root>/models/` and refresh the
  model list. On a default Windows install this is
  `%APPDATA%\Loom\control-plane\models\`. Manually copied models are checked
  for safe names, plain files and the `GGUF` magic, not for authenticity.
- Recommended downloads pin the source, size and SHA-256 across the built-in
  multi-family GGUF catalog and stream through Loom's outbound-policy loopback
  relay (`libaria2` on Windows when `loom_aria2.dll` is verified, falling back
  to Loom's Range engine). Custom downloads accept a public HTTPS `.gguf` URL
  and an optional expected SHA-256. Without a publisher digest Loom checks
  transfer integrity, not authenticity. Pause (`POST /v1/ai/local-models/pause`)
  suspends the active transfer in place and preserves resumable `.part` data;
  cancel discards it. A completed model becomes visible only after verification,
  without overwriting an existing file.
- Loom checks `runtimes/llama-server/` in its control-plane directory first,
  then the installed daemon directory and its `runtime/` subdirectory, then
  an absolute `LOOM_LLAMA_SERVER` path. One-click runtime installation is
  available for Windows x64; on Linux, supply a trusted runtime manually.
- The runtime starts only for an inference request. It listens on loopback,
  uses a launch-specific token, and exits on a managed model change, manual
  stop, daemon exit, or an idle interval (300 seconds by default). For an
  external loopback server, readiness means configured, not probed, and Loom
  does not start or stop that server.

On Windows x64, `apps/daemon/test-support/ai_model_acceptance.mjs` verifies
downloads and the real daemon/model lifecycle in a disposable directory. Pass
the daemon executable and the temporary parent directory; optionally pass a
trusted prior acceptance stage to reuse completed downloads. The receipt records
completion and the pinned model filename, not raw download responses. Only reuse
a stage you created and trust: the receipt is not an integrity check for the
copied runtime or model. The receipt contract can be tested without downloading:

```powershell
node --test apps/daemon/test-support/ai_model_acceptance_receipt.test.mjs
```

To exercise an installed, unmodified signed translation package, point
`LOOM_ACCEPTANCE_SIGNED_SOURCE` at its existing control plane,
`LOOM_ACCEPTANCE_MODEL_STAGE` at the acceptance stage's `control` directory,
and `LOOM_ACCEPTANCE_TEMP` at a disposable parent directory, then run:

```powershell
cargo nextest run --locked -p loom-daemon --no-default-features --features runtime-defaults,scoped-tests --config-file .config/nextest.toml --run-ignored ignored-only -E 'test(=ai_models::tests::signed_package::original_signed_package_uses_local_and_gateway_without_reactivation)'
```

The test copies the existing package and its matching grant into isolation.
It uses real GGUF inference and a loopback Gateway fixture, not a live upstream.

### Origin security rules

The base URL must be an origin without embedded credentials, a path, query, or
fragment:

- **Loopback (`GatewayOriginKind::Loopback`)**: Literal IP loopback hosts
  (`127.0.0.1`, `[::1]`, IPv4-mapped loopback IPv6) allow cleartext `http://` or
  `https://` and always bypass system proxies (`.no_proxy()`).
- **Private LAN (`GatewayOriginKind::PrivateLan`)**: Literal RFC1918 IPv4
  (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`) and IPv6 ULA (`fc00::/7`)
  addresses allow cleartext `http://` or `https://` for home/intranet Gateway
  deployments and always bypass system proxies (`.no_proxy()`).
- **Remote TLS (`GatewayOriginKind::RemoteTls`)**: Public IP addresses and all DNS
  hostnames strictly require `https://` with standard certificate validation.

HTTP redirects are never followed, including same-origin redirects. Every 3xx
response is a typed HTTP status error so bearer credentials and chat payloads are
never replayed to a `Location` destination. Response bodies are bounded to 2 MiB.

## Relay and capability endpoints

`loom-daemon` exposes direct relay endpoints (available to admin callers and, for
`status`/`models`/`chat/completions`, to paired LAN device sessions):

```http
GET  /v1/ai/status
GET  /v1/ai/config
PUT  /v1/ai/config
GET  /v1/ai/models
POST /v1/ai/chat/completions
```

Administrator-only model management:

```http
GET  /v1/ai/routing
PUT  /v1/ai/routing
PUT  /v1/ai/capability-model
GET  /v1/ai/gateway-models
POST /v1/ai/local-models/download
POST /v1/ai/local-models/pause
POST /v1/ai/local-models/cancel
POST /v1/ai/local-models/delete
POST /v1/ai/runtime/stop
POST /v1/ai/test
```

`PUT /v1/ai/capability-model` binds an individual capability (`pluginId`) to a
specific managed `.gguf`, external loopback model, or Gateway model (or clears
the binding to follow the global default); in `local` default-route mode, a
Gateway binding never overrides offline isolation. `GET /v1/ai/gateway-models`
fetches `/v1/models` from the configured Gateway so operators can sync its model
list. `GET /v1/ai/status` preserves the Gateway fields and adds a routing summary;
inventory and download state are exposed only by the management routes.

It also exposes unified capability invocation with durable run evidence:

```http
POST /v1/invoke
```

- `ai.chat.v1`: forwards `{ "messages": [...], "model": "...", "temperature": ... }`
  using the same model routing and records durable `run_started` →
  `capability_completed` / `capability_failed` evidence. An unavailable route
  returns HTTP `503`, without a synthetic completion.
- `loom.runtime.probe.v1`: deterministic local hub capability used to verify
  `/v1/invoke`, concurrent worker scheduling, and `SqliteRunEvidenceStore`
  transitions without requiring an external Gateway.

`GET /status` reports an additive `ai_gateway` object (`enabled`, `configured`,
`source`, `origin_kind`, `default_model`, `timeout_secs`, `has_token`) without
probing Gateway or exposing the bearer token.

## Durable evidence storage

The packaged daemon uses `LOOM_RUN_STORE_PATH` when configured, otherwise
`<control-plane-root>/runs/loom-runs.sqlite3`. Library fixtures can use the
in-memory store. Selecting persistent storage never silently falls back to memory
after an open, schema, or integrity error.

Schema v1 is defined in `crates/loom_durable/src/run_store/sqlite.rs`: `runs`
stores the indexed ID/status, canonical JSON, and creation/update timestamps;
`run_events` stores an autoincrementing sequence, run ID, kind, and object fields.
Opening validates the schema, `PRAGMA quick_check`, indexed identity/status, and
bounded JSON records before serving. Interrupted-run recovery marks stale `running`
records as `failed` with `daemon_restarted` and appends `run_interrupted` without
replay.

## Verification

Targeted gates:

```powershell
cargo fmt --all -- --check
cargo test --locked -p loom_gateway
cargo test --locked -p loom-daemon
```

Packaged smokes:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass `
  -File .\scripts\Invoke-LoomGatewayBrainPlanSmoke.ps1 `
  -PackageDir .\release\Loom\<versionId>

powershell.exe -NoProfile -ExecutionPolicy Bypass `
  -File .\scripts\Invoke-LoomRunPersistenceSmoke.ps1 `
  -PackageDir .\release\Loom\<versionId>

powershell.exe -NoProfile -ExecutionPolicy Bypass `
  -File .\scripts\Invoke-LoomDaemonConcurrencySmoke.ps1 `
  -PackageDir .\release\Loom\<versionId>
```
