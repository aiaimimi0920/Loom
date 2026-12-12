# Neuro UI Integration (`@neuro/ui`)

Loom's React presentation layer (`apps/desktop`) consumes the shared `@neuro/ui` component library from the `NeuroDesign` repository without copying design-system component source into Loom. Rust crates, `loom-daemon`, Tauri IPC, API clients, and task lifecycles remain owned by Loom.

## Local layout and synchronization

In a local multi-repo workspace where Loom is checked out at `C:\Users\Public\Project\Loom` and `NeuroDesign` is checked out at `C:\Users\Public\nas_home\NeuroDesign`, `apps/desktop/package.json` references:

```text
file:../../../../nas_home/NeuroDesign/packages/react/neuro-ui
```

For a clean install, use Python 3.11+, Git, Node.js `22.22.2` and npm `11.21.1`.
From a fresh `Project/Loom` run **`python scripts/prepare_neuro_ui.py`**. This fetches the
CI-pinned public commit into the missing sibling directory, builds the library, installs
desktop dependencies and compares copied JS, types and CSS. It refuses a dirty or
different checkout, existing dependency trees or build output. Use `--check` for a
read-only verification of a prepared layout. A failed partial install is left for
inspection; use a new isolated layout instead of resetting an active development tree.
Then run `npm run typecheck`, `npm test` and `npm run build:web` in `apps/desktop`.
On Windows also run `npm run build` for the desktop frontend. On Linux, keep
`apps/desktop/dist/web` in the build context and run
`docker build --build-arg LOOM_EDITION=web .` at the repository root.
This procedure retains the sibling source dependency; it does not fetch a
published UI package or attest an existing build's provenance.

For manual setup in an isolated sibling checkout at the pinned revision:

```powershell
npm ci --no-audit --no-fund
node scripts/build.mjs --library --theme neuro
```

Then in Loom's `apps/desktop`:

```powershell
npm ci --no-audit --no-fund
npm run typecheck
npm test
```

`.npmrc` keeps `install-links=true` so npm copies the built package artifacts rather than creating cross-drive symlinks. `npm run ui:sync` rebuilds only `@neuro/ui`, refreshes the installed package copy when build outputs or metadata change, and verifies single-instance `react` / `react-dom` resolution. Do not run concurrent `npm install`, `npm test`, or `npm run build` commands in `apps/desktop` at the same time. Compiled Loom desktop and web bundles are self-contained and do not read `NeuroDesign` at runtime.

From `apps/desktop`, `npm run test:account-browser` checks account-session isolation and `node tests/run-account-browser.mjs canvas` checks workflow/daemon selection, mutations, and polling. Both mount the real React UI in local Chromium with synthetic daemon responses.

`node tests/run-account-browser.mjs frameworks` checks keyboard focus, selection, and panel visibility in the actual Installed and Store Art tabs before exercising framework installs.

`node tests/run-account-browser.mjs settings` checks online autosave, failed loads and offline edits using the same React harness. After `cargo build --locked -p loom-daemon` from the repository root, `node tests/run-account-browser.mjs managed-settings` runs the Rust-rendered Tea/Otter/Talk forms against a disposable loopback daemon. It checks consecutive saves, stale tabs and preservation of non-editable fields without using an installed Loom instance.

`node tests/run-account-browser.mjs virtual-screens` exercises the real canvas split and wall-image picker, including switching daemons while an upload is pending. It uses synthetic daemon responses and does not contact a physical display.

`node tests/run-account-browser.mjs ai-models` includes the Capabilities panel.
It checks independent installed, grant and catalog reads, service switches,
cancelled approval, late writes and installation followed by failed refresh.
This is not a model download or an end-to-end OCR run.

## Clean CI checkouts

The four desktop UI workflow jobs (`ci.yml/windows`, `build-windows.yml/build`, `release-tag.yml/release`, and `compile-windows.yml/compile`) check out Loom at `Project/Loom` and `aiaimimi0920/NeuroDesign` at `nas_home/NeuroDesign` (pinned to an exact reviewed commit SHA with `persist-credentials: false`).

Windows CI and candidate builds may reuse **NeuroDesign's** installed `node_modules` on an exact match of the checked-out revision, runner OS/architecture, Node/npm versions, and install inputs. A miss runs `npm ci`. Compile-only and tagged release jobs reuse npm's download cache, not an installed dependency tree: they always run `npm ci`. All four build the UI library before installing the desktop dependencies; none restores Loom's desktop `node_modules`.

The Docker job uses the same checkout layout and pinned versions, installs npm into a runner-local prefix, and builds the library and Web assets from clean installs. Non-UI jobs keep standalone root checkouts. `scripts/tests/neuro-ui-ci-layout.test.cjs` (invoked by `Test-GitHubActionsContract.ps1`) verifies the desktop job layout, cache boundaries and artifact paths.

## Ownership boundaries between Loom and `@neuro/ui`

- **Theme and tokens**: `LoomUiProvider` tracks `data-loom-theme` and OS color-scheme changes while `.neuro-root` maps application semantic variables onto `--n-*` tokens (`--n-mono` for monospace, standard focus rings, `prefers-reduced-motion`, and `forced-colors` handled by `@neuro/ui`). The Otter canvas retains its dedicated dark-surface and high-contrast edge rules.
- **Display language and localization**: `apps/desktop/src/i18n/` (`DisplayLanguage`, `Catalogs`, `uiText`, `uiFormat`, and `useUiText`) owns compile-time domain-sharded UI copy under `apps/desktop/src/locales/en/` (source of truth and fallback) and `apps/desktop/src/locales/zh-Hans/`. Target language switching (`en` / `zh-Hans`, default `en`) updates active components synchronously without restarting the desktop shell or daemon.
- **Dialogs, feedback, and focus**: `AppFeedback` owns notification queuing and Promise-based confirmation lifecycles; `@neuro/ui` `Dialog` and `ConfirmDialog` own focus trapping, `Escape` handling, scroll locking, and focus restoration. Busy dialogs block dismissal until in-flight mutations settle, and stale async responses from closed or switched sessions are invalidated before mutating UI state.
- **Domain controllers stay in Loom**:
  - **MCP Hub & Trove Store**: `@neuro/ui` `Tabs`, `Panel`, `Badge`, `Dialog`, `Field`, `Notice`, and `EmptyState` render installed services and Trove (`https://assetlibrary.aiaimimi.com`) MCP store cards, while `McpHub` owns server enable/disable/test/install state, URL and argument parsing, and write-only `CredentialStore` / Hosted Accounts bindings.
  - **Frameworks, Capabilities, and Arts**: `DataTable`, `Dialog`, `MultiSelect` (inline up to six options, searchable dropdown above six), and form primitives render installed catalogs, Trove Art/Capability store listings, permission-approval dialogs, the four-mode Art creation wizard, and Art parameter/binding editors. Package validation, digest-bound permission grants, `valueBindings` / `credentialBindings`, and sequential save-then-upgrade ordering remain in Loom hooks (`useArtScriptSource`, `useArtMcpDiscovery`, `useArtWorkflowInterface`, `useArtCreationSubmission`, `artEditModel`).
  - **Devices, Connections, and Virtual Screens**: standard inputs, switches, segmented radios, disclosures, and tables render paired devices, LAN/peer/Cloud Relay settings, projection rules, and unified Virtual Screens / Tile Walls (`virtualScreens.ts`), while `useManagedDevicesController` and wall controllers own polling, CAS revisions, connection-code omission/clearing, and scene presentation commands.
  - **Account Workspace, Workflow Canvas, and App Shell**: `NavigationItem` and `IconButton` drive sidebar navigation (`MCP`, `Art`, `Canvas`, plus utility `Devices`, `Account`, and `Settings`), responsive collapse state, and window controls; `AccountWorkspacePanel` manages NAccount login and unified local/cloud Hosted Accounts; native key-chord capture (`ShortcutSlotsEditor`), hidden `<input type="file">` pickers, and interactive `OtterCanvasSurface` / `OtterCanvasNode` viewport, port-anchor, and Bezier-edge rendering remain custom Loom components.
