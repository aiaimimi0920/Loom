# Loom test inventory

Use this map to choose the owner of a regression test before adding, moving, or
removing it. See [the development manual](DEVELOPMENT.md) for completion gates.
The [case-by-case review ledger](TEST_REVIEW.md) tracks examined cases and the
remaining work separately from this inventory.

| Test surface | Discovery and entry points | Coverage that must stay separate |
| --- | --- | --- |
| Rust workspace | `cargo nextest run --locked --workspace --all-targets --config-file .config/nextest.toml`; `cargo test --doc --locked --workspace` for doctests | Library units in `crates/` and `apps/`; actual executable contracts in `apps/daemon/tests/`; CLI, Art Store and plugin CLI tests. Nextest does not run doctests. Platform and feature gates affect discovery; option-specific jobs such as local-channel `server` need their own evidence. |
| Daemon | `apps/daemon/src/lib.rs` selects the HTTP suite and domain slices; component-local tests directly exercise stores, queues, and executors | Local Rust validators do not replace authenticated HTTP, on-disk recovery, or cross-process startup checks. Live, Wall, Surface, Art and Projection also have opt-in native cases. |
| Desktop Web | `npm test`, `npm run typecheck` and `npm run test:account-browser -- <suite>` from `apps/desktop` | Central i18n/design checks and owning UI contracts cover source-level rules. `account`, `canvas`, `settings`, `frameworks`, `ai-models` and `virtual-screens` use Chromium with synthetic daemon responses; `managed-settings` uses a disposable real daemon. See [the UI guide](NEURO_UI.md). |
| Native desktop wrapper | `cargo nextest run --locked --all-targets --manifest-path apps/desktop/src-tauri/Cargo.toml --config-file .config/nextest.toml`, after a desktop frontend build | Not in the root workspace. These process and command contracts do not exercise installed-app launch, Windows input/focus, WebView2 or real Otter devices. |
| Framework runtime host | `cargo nextest run --locked --all-targets --manifest-path framework-packages/runtime-host/Cargo.toml --config-file .config/nextest.toml` | Not in the root workspace. The packaged binary identity check, pooled MCP execution, and opt-in image-search case with separate plugin source cover different boundaries. |
| SDKs | `sdk/capability/Test-Templates.ps1`; the TypeScript fixture command in `sdk/otter-art/README.md` | Fake-host checks run all three language templates; SDK type fixtures check declarations, not native rendering or runtime behavior. Surface examples and packaged Surface contracts cover a separate host boundary. |
| Tooling and release | `scripts/tests/`, `scripts/test_development_quality.py`, top-level `scripts/Test-*.ps1`, `.github/workflows/ci.yml` and the owning workflows | Keep CI classifiers, dependency/release contracts, local fixture smoke tests, artifact verification, and physical Windows input as distinct gates. A manual command not referenced by CI is not necessarily unused. Live Relay's measurement/comparison suites are listed in its [protocol guide](../protocol/LIVE_SCREENSHOT_PROTOCOL.md). |

## Rules for consolidation

- Remove the weaker assertion only when an owning test checks the **same
  source or behavior at the same boundary**. For example, the desktop-wide
  i18n tree scan replaces per-component copies of the raw CJK check, not
  the component's legacy-control or localized-label assertions.
- Make the behavior distinguishable from a fallback. Give an asset URL test
  only the URL; give a recovery test a reopened store; verify startup
  environment at the resulting process's status endpoint. Treat timeouts,
  unavailable fixtures, ignored tests and skipped assertions as distinct from
  successes.
- A test harness entry used solely as a child process is a fixture, not a
  standalone pass. Its parent must select it by exact name and opt in, and the
  parent must observe the intended child result. External live tests must also
  be selected explicitly with their required environment; do not run every
  ignored test together.
- Use the configured Nextest or browser entry point for the result. Counts
  from grepping source attributes can include non-Windows cases, shared
  fixtures and tests gated by features. A headless or synthetic result must not
  be reported as native, cross-device or release-artifact validation.

## December 2026 inventory pass

The starting source inventory contained 1,749 Rust test declarations in 417
tracked files, 82 desktop Node test files, seven Chromium suites, and 70
named test/smoke entries under `scripts/` and `.github/`. These are discovery
counts, not executed or semantically audited test totals. The review mapped the
suite entry points and checked candidate duplicates against their owning code;
it did not prove equivalence for every remaining assertion.

The changes concentrate on same-layer desktop assertions, child-only MCP and
Windows fixtures, persisted Surface/AI/device state, the Otter asset URL path,
and script contracts that previously accepted an unrelated result. Keep
unverified opt-in paths distinct: the native Projection bootstrap now uses
the production discovery writer instead of a hand-written document, but
still needs a pinned native joint run to verify the consumer. The Linux
supervisor's nested worker remains a separate platform-only follow-up.
