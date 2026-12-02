# Loom Documentation Index

Use the documents below as the authoritative reference for operating, integrating with, and extending Loom. Live Rust/TypeScript source, JSON Schemas (`protocol/schemas/`), and contract test suites remain the ultimate source of truth.

## Core architecture, security, and development

- [Root README](../README.md): overview, build editions (`desktop`, `web`, `api`), client/server modes, CLI, outbound/inbound MCP, AI Gateway relay, container deployment, and validation commands.
- [Architecture](ARCHITECTURE.md): system boundaries, workspace crates and applications, bounded HTTP request execution, package storage layout, and runtime subsystems.
- [Development manual](DEVELOPMENT.md) and [contributing guide](../CONTRIBUTING.md): effective-code-line thresholds (`150` target / `500` acceptable / `700` max soft exception), module splitting, security/lifetime/performance review, fast domain checks, and CI quality reports.
- [Runtime security boundaries](RUNTIME_SECURITY.md): header-only HTTP upload admission, `loom_native_image` per-job resource caps, and Linux Bubblewrap + `pidfd` process-tree containment.
- [Dependency security](DEPENDENCY_SECURITY.md): lockfile inventory contract, OSV vulnerability scanning, exception rules, and incident response.

## Companion integration, Trove store, Hosted Accounts, and UI

- [Otter, Workflow, and Companion integration](OTTER_INTEGRATION.md): global Otter connection control, two-level Host -> App Sessions hierarchy and Virtual Screens, Live Otter Canvas projection (ports and Bezier wires), `loom.workflow.v1` DAG/hybrid relay and child Art dependencies, multi-device sync/history archive, Otter display language, and Companion App Settings Hub.
- [Gateway integration](GATEWAY_INTEGRATION.md): global AI Gateway configuration (`/v1/ai/*`), LAN/remote origin rules, and durable `ai.chat.v1` invocation.
- [AssetLibrary (Trove), NAccount, Hosted Accounts, and Download Engine](ASSET_LIBRARY_INTEGRATION.md): NAccount PKCE login (`/v1/naccount/*`), Hosted Accounts vault & sync (`/v1/hosted-accounts/*`), Trove catalog/download/install (`/v1/asset-library/*`), in-process `libaria2` / portable download engine, unified local store (`GET /v1/store/catalog`), forward-slash ZIP rule, and reserved Cloud Relay configuration (`/v1/cloud-relay/*`).
- [Neuro UI integration](NEURO_UI.md): `@neuro/ui` local linking, pinned clean-CI checkout layout and cache, and UI-versus-controller ownership boundaries.

## Plugins, official capabilities, samples, and wire protocols

- [Public protocols and JSON Schemas](../protocol/README.md): normative wire specifications for Frameworks (`loom.framework.v1`), Otter Bridge & Surface (`loom.hook.v1`, `loom.surface.v1`), [Device Sessions](../protocol/DEVICE_SESSIONS.md), [LAN Connection](../protocol/LAN_CONNECTION.md), [Local Bridge Security](../protocol/LOCAL_BRIDGE_SECURITY.md), [Local Art Execution v3](../protocol/LOCAL_ART_EXECUTION.md), [Live Screenshot v1](../protocol/LIVE_SCREENSHOT_PROTOCOL.md), [Projection Protocol](../protocol/PROJECTION_PROTOCOL.md), [QR Projection v2](../protocol/QR_PROJECTION_V2.md), and [Tile Walls](../protocol/WALL_PROTOCOL.md).
- [Plugin development](plugin-development.md): authoring Frameworks, Arts, and Capability Plugins with `loom-plugin` and the standalone Plugin SDK.
- [Plugin security, permissions, and trust](plugin-security.md): Ed25519 signing, trust store and revocation, permission vocabulary and enforcement matrix, `CredentialStore`, outbound peer/proxy binding, and OS isolation boundaries.
- [Official Capability Plugins](OFFICIAL_CAPABILITIES.md): `neuro.official/ocr` (text OCR, CTC spans, QR/barcode decoding, golden quality evaluation) and `neuro.official/text-translation` (`gateway`/`local`/`auto` paragraph broker).
- [Sample Arts, MCP Server Packages, and Surface Prototypes](SAMPLE_PACKAGES.md): `neuro-image-search`, `stock-monitor` (`stock-api =2.9.0`), `image-blend-compress` workflow Art, and `loom.surface.v1` acceptance prototypes.

## Release and provenance

- [Release provenance](release-provenance.md): clean-source vs. `-DevelopmentOnly` builds, streaming ZIP packaging, manifest/checksum verification, bounded smoke diagnostics, GitHub OIDC attestations, and draft-first publication.
- [GitHub release notes template](GITHUB_RELEASE_BODY.md): public release body consumed by `.github/workflows/release-tag.yml`.
