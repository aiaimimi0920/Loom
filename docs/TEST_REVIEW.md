# Loom case-by-case test review

Baseline: `61b66ec917778431f2874668bc49cb8e7dc857e5` (`V0.3.4`). This
ledger summarizes the case review against the owning implementation. It records
why representative cases were kept or changed; related unchanged cases are
grouped by owner. Test execution counts are not review counts. Unless explicitly
noted, case references are to the baseline, so renamed or removed cases remain
identifiable.

## Live Relay scripts

29 cases reviewed; 31 run after splitting the sampling-mismatch check.

| Baseline case | Decision and reason |
| --- | --- |
| [`live-relay-measurement.test.mjs`](../scripts/tests/live-relay-measurement.test.mjs):6, fixed snapshot fields | Keep: white-listed numeric/boolean fields and hashed identity, not raw response data. |
| :19, invalid snapshots | Keep: validate identity, mandatory diagnostic shape, integer bounds and sample values on intake. |
| :30, window deltas | Keep: subtract pre-existing counts and do not count a repeated observation or claim receiver FPS. |
| :51, counter rollback and epoch transitions | Keep: sampler starts a new segment; the comparator instead rejects mixed evidence. |
| :65, unrelated source and backwards time | Keep: prevent unrelated observations from forming a run. |
| :73, failed writes | Keep: observe failures without crediting them as successful delivery. |
| :85, bounded retention and single sample | Keep: instance sample cap and absent single-sample rate, independently of HTTP body size. |
| :94, precision near safe integer limit | Keep: accepted large counts must not erase small increments. |
| [`measure-live-relay.test.mjs`](../scripts/tests/measure-live-relay.test.mjs):29, options | Keep: destination origin, session ID, time bounds and token CLI boundary. |
| :43, HTTP sampling | Keep: real loopback credentials, GET path and redacted report; limits are independently checked below. |
| :66, HTTP 302 | Keep: exact redirect rejection, without retries or following. |
| :66, HTTP 401 | Keep: explicit unauthenticated status maps to `measurement_http_denied`. |
| :66, HTTP 403 | Keep: explicit unauthorized status also maps to `measurement_http_denied`. |
| :66, HTTP 500 | Keep: other upstream failures map to `measurement_http_failed`. |
| :80, declared oversize | Strengthen: only send oversize headers, so a streaming cap cannot make the case pass. |
| :80, chunked oversize | Keep: actual oversized body with no length header isolates the streaming cap. |
| :92, stalled/malformed/cancelled request | Strengthen: cancel after the fixture has received the request; assert stop reason. Keep per-request timeout and invalid JSON checks. |
| :107, closed session | Assert the exact single GET, not just the count; no close request is sent. |
| :115, total deadline | Keep: overall bound beats a longer request timeout. |
| :124, invalid credentials | Keep: explicit auth validation error rather than a connection failure. |
| :131, unsafe environment | Keep: probe the actual sampling and CLI guards with a simulated environment; not a real TLS test. |
| :137, CLI exclusive output | Keep: UTF-8 report and no request or overwrite when output exists. |
| [`compare-live-relay.test.mjs`](../scripts/tests/compare-live-relay.test.mjs):34, actual deltas and redaction | Strengthen: put the synthetic private field on the raw side that supplies the returned conditions; assert the exact allowance. |
| :50, different declared conditions | Keep: each valid declared condition is changed independently. |
| :59, ineligible observations | Remove the unreachable second mutation from the missing-forward variant; retain independent viewer-change rejection. |
| :86, imported counter bounds | Keep: imported reports still go through sampler integer validation. |
| :92, mismatched sampling | Split into individually valid windows with excess drift, equal windows with differing counts, and equal observations with different settings. |
| :101, bounded jitter | Keep: positive boundary and rates calculated using actual elapsed time. |
| :110, file and CLI report | Strengthen: the CLI must actually write the same report bytes as the file API. |

## Daemon Surface resources

15 cases reviewed and run. Files are under
[`surface_resources/tests`](../apps/daemon/src/surface_resources/tests).

| Baseline case | Decision and reason |
| --- | --- |
| `content.rs:10`, oversized file | Rename to claim rejection only, not measured read volume; use the configured cap plus one. |
| `content.rs:39`, content-addressing and reload | Keep: distinct leases on one descriptor, plus identity and access after restart. |
| `content.rs:124`, renewal of expired lease | Strengthen: close and reopen the store, observe removal of the old lease and read bytes using the renewed snapshot lease. |
| `content.rs:166`, verification stamp | Keep the same-stamp fast path and direct read rejecting tampered bytes; test changed-stamp rejection separately from cache eviction. |
| `leases.rs:10`, cap/debounce/restart | Keep: registration and duplication cap, no rejected object on disk, and flush on drop. |
| `leases.rs:85`, duplicate TTL | Keep: fresh expiry extends a short lease without shortening a long one. |
| `leases.rs:127`, duplicate expired lease | Keep: matching expired lease is still refused and removed; not recovery renewal. |
| `garbage_collection.rs:11`, referenced object | Keep: reference alone protects an object; removing it deletes both persisted halves. |
| `garbage_collection.rs:50`, young object | Keep: age grace is distinct from reference protection. |
| `garbage_collection.rs:74`, orphan halves | Keep: delete only known orphan halves, not the lease table, temporary write or unrelated file. |
| `persistence.rs:10`, reject low GC age | Keep: reject before filesystem side effects. |
| `persistence.rs:22`, allow higher GC age | Keep: use the configured value, not just accept the argument. |
| `persistence.rs:33`, unchanged reopen | Keep: mtime and debounce epoch show no rewrite without a sleep. |
| `persistence.rs:62`, normalize lease cap | Strengthen: expiry and ID order differ; compare exact retained records in memory and on disk after the first reopen. |
| `persistence.rs:103`, damaged objects | Keep: missing and truncated objects lose their leases while intact content remains readable. |

## Local Art service HTTP

15 cases reviewed and run. Files are under [`apps/daemon/src/tests`](../apps/daemon/src/tests).
These exercise authenticated HTTP and a signed plugin process, not native display.

| Baseline case | Decision and reason |
| --- | --- |
| `local_art_service_http.rs:56`, execute once | Keep: idempotent terminal replay preserves JSON `null`; changed input conflicts. |
| `local_art_service_http.rs:84`, forgery and revocation | Keep: invalid signature, binding and service checks, cross-device rejection, and revoked query/submit. |
| `local_art_service_http.rs:115`, second session | Keep: same device with another session cannot query or cancel an owner's task. |
| `local_art_service_http.rs:149`, cancel and timeout | Keep: real progress before cancel, process cleanup and separate timeout. |
| `local_art_service_http.rs:177`, oversized output | Keep: exact result-size error and omitted output. |
| `local_art_service_http.rs:191`, shutdown | Keep: observe progress, stop daemon and check process list. Does not separately observe internal worker joining. |
| `local_art_service_http.rs:203`, retention cap | Keep: reject new call at capacity while completed calls can be replayed. |
| `local_art_service_http.rs:223`, disable with task | Keep: see the process disappear before polling the task. |
| `local_art_service_http.rs:252`, disable without task | Keep: unrelated prewarmed process lives and serves a different call. |
| `local_art_service_images_http.rs:31`, staged bytes | Keep: child reads original bytes; replay, conflict and staging cleanup are observable. |
| `local_art_service_images_http.rs:57`, image authorization and wire format | Keep: permission, request format, signature and binding checks; generic `failed` alone does not show no dispatch. |
| `local_art_service_images_http.rs:79`, cancellation and revocation | Reuse the progress helper. Name the two actual outcomes: cleanup on cancel and revoked resubmit failure. |
| `local_art_service_images_http.rs:105`, admission limits | Keep: exact header boundary and actual large input reach the original task; not a maximum-size transfer. |
| `local_art_service_image_output_http.rs:15`, PNG output and replay | Assert original-byte digest, dimensions and owner from the request. Cancel blocks retrieval; storage budget reclamation is a separate unit contract. |
| `local_art_service_image_output_http.rs:33`, forgery, invalid output, cancel and revoked poll | Assert the precise invalid-PNG result and wait for genuine task progress before cancel. Revoked poll is separately observed. |

## Desktop client contracts

19 baseline cases reviewed and 19 resulting cases run in `npm test`: one unused
wrapper case removed, one bridge case split. Files are under
[`loomApi`](../apps/desktop/src/services/loomApi).

| Baseline case | Decision and reason |
| --- | --- |
| `walls.test.ts:16`, locale parity | Remove the duplicate: the embedded catalog test loads both Device shards and checks the same parity. |
| `walls.test.ts:20`, saved image references | Keep: persisted choices remain after the original owner and upload state are gone. |
| `walls.test.ts:28`, geometry fixture and invalid edits | Keep: public fixture compatibility plus overlap, crop and finite bounds. |
| `walls.test.ts:48`, append tile | Remove the internal array-identity assumption; keep value, placement ID and draft isolation. |
| `walls.test.ts:63`, Wall CAS | Assert the actual route as well as method, revisions and no retry. |
| `walls.test.ts:79`, split fragments and cross-wall geometry | Keep: endpoint, geometry and coexistence rules distinct from simple edits. |
| `walls.test.ts:149`, eligible sources | Keep: exclude closed sessions and previews while retaining formal output and disconnected active sessions. |
| `otter.test.ts:7`, workflow export | Assert encoded ID, exact route/method/body, explicit target and default name. |
| `otter.test.ts:37`, node parameter wrapper | Remove with the unused private desktop wrapper. The daemon endpoint remains. |
| `projectionPeers.test.ts:20`, peer mutations | Keep: revisioned exact requests and old bodyless `DELETE` behavior. |
| `projectionPeers.test.ts:38`, probe verification | Require rejection for an explicitly unverified result even when identity and revision match. |
| `projectionPeers.test.ts:48`, malformed/oversized/duplicate peers | Use distinct IDs at 16 and 17, so duplicate refusal cannot cover up loss of the cap. |
| `projectionPeers.test.ts:56`, revision conflict | Keep: propagation after one request, not retry. |
| `projectionPeers.test.ts:66`, TLS export fields | Keep: preserve certificate fields with bounds; no TLS handshake claim. |
| `projectionPeers.test.ts:76`, bridge and invite | Split: exact decoded UTF-8 invite fields, and separate checks for directory and exact connect/approval/rejection requests. |
| `projectionSettings.test.ts:7`, group name | Keep: byte boundary and rejection of strings containing controls, not only controls. |
| `projectionSettings.test.ts:20`, settings directory | Assert actual local and remote identities, names and members with a partial peer directory. |
| `projectionSettings.test.ts:31`, settings save | Assert the owning path, method, payload and response revision. |
| `projectionSettings.test.ts:41`, invalid settings and group cap | Use unique group IDs at 32 and 33 to isolate the length check. |

### AI Models Chromium scenario

Reviewed steps 1–4 in [`ai-models.browser.tsx`](../apps/desktop/tests/ai-models.browser.tsx).
Require both capability cards before checking selector presence/absence.
Keep model binding, route autosave and download lifecycle checks. Require exactly
one Gateway save with the expected payload. Use a single synthetic Enter event
for each Radix tab switch; this is not a physical keyboard test. Wait for new
poll data to affect the rendered primary route, then check that the operator's
Local Models selection wasn't replaced by automatic Gateway selection.

## Linux process cases

17 declarations reviewed by source (two are subprocess fixtures). Windows does
not compile these branches, and local Ubuntu WSL lacks Rust and `/usr/bin/bwrap`.
The harness changes require the Linux CI gate for runtime evidence. Files are under
[`loom_process/src`](../crates/loom_process/src).

| Baseline case | Decision and reason |
| --- | --- |
| `linux_tests.rs:45`, leader exit | Keep: natural exit must close pipes held by descendants. |
| `linux_tests.rs:58`, timeout | Keep: timeout frees blocked large stdin and output. |
| `linux_tests.rs:71`, managed drop | Keep: independently exercise `ManagedChild` drop and EOF. |
| `linux_tests.rs:85`, cancellation | Keep: explicit cancellation after readiness is not timeout. |
| `linux_tests.rs:130`, output limit | Keep: limit returns promptly; not an independent PID liveness test. |
| `linux_tests.rs:143`, nested runtime | Keep: require execution and positive child marker. |
| `linux_tests.rs:162`, `nested_worker` | Explicit ignored fixture, selected by the parent; require the worker phase and its positive marker. |
| `linux_tests.rs:174`, supervisor override | Name and assert the rejected override, not a missing supervisor binary. |
| `linux_tests.rs:184`, relative working directory | Keep: compare actual and expected canonical directory. |
| `linux_tests.rs:201`, execution errors | Keep: distinguish missing/unexecutable targets from an actual exit 127. |
| `linux_tests.rs:215`, interpreter environment | Keep: the input does not affect the trusted launch path. |
| `linux_tests.rs:223`, pre-aborted setup | Assert separate timeout and cancel errors, and check the target remains unexecuted for each. |
| `linux_supervisor_tests.rs:6`, pinned supervisor | Keep: distinct identity contract of selected supervisor files. |
| `linux_supervisor_tests.rs:28`, `remount_worker` | Select the ignored fixture explicitly in all three phases. Require a positive marker from the rejection phase as well as the existing successful nested launch. |
| `linux_bootstrap.rs:142`, same namespace channel | Keep: rejects the connected same-namespace socket. |
| `linux_bootstrap.rs:148`, unconnected channel | Keep: rejects the unconnected socket. |
| `linux_handshake.rs:156`, stalled admission | Keep: interrupt an in-progress wait, not just reject when already expired or cancelled. |

## Desktop Node: baseline census reconciled

The `npm test` globs cover **82 files and 385 baseline declarations**:
56 service-root files (286 declarations), 20 `loomApi` files (76), five
components/i18n files (22) and one Tauri version-alignment file (1).
Two loop-generated sets add three registrations, for 388 baseline cases.
All 82 files were reviewed. The current pass removes a redundant Capability
lifecycle case, duplicate styling case and duplicate Wall catalog case, and
adds an MCP catalog case: 386 registrations after these edits.

| Baseline case(s) | Decision and reason |
| --- | --- |
| `loomApi/capabilities.test.ts`, install and lifecycle | Consolidate same-layer lifecycle requests; retain exact HTTP requests and the digest on enable. |
| `loomApi/wallImages.test.ts`, image response | Use distinct wrong-id, wrong-MIME and wrong-size responses, not one response rejected for several reasons. |
| `loomApi/shortcutPolicy.test.ts`, shortcut validation | Exercise each list element shape independently. |
| `loomApi/otterConnections.test.ts`, errors | Distinguish HTTP 401 from network or parse failures. |
| `otterBridgeBrowserClient.test.ts:38,61,73,99,111,126,135` | Observe independently changed channels; one in-flight read; late unsubscribe/dispose rejection via external counters; idempotent disposer; inert non-native path; listener errors do not block other listeners. Remove assertions from callbacks where the implementation catches them. |
| `otterBridgeAvailability.test.ts:21,47,76` | Keep successful startup and healthy cadence; exercise both read and start failures; require a real in-flight read before testing disposal. |
| `artAuthoring.test.ts:32,64` | Compare all execution fields and optional runtime; missing command must fail independently of schema-required fields. |
| `cloudCatalog.test.ts:50` | Separate Art metadata from the previously uncalled MCP entry point. Isolate official and signed criteria, then assert the MCP package identity, transport, installation source, and cursor. |
| `cloudPackageInstall.test.ts:30,42` | Enforce one exact POST and no request for invalid selection; keep install-specific errors, centralize generic redaction in `naccount.test.ts`. |
| `neuroDesignCompliance.test.ts:29,114`; `themeContrast.test.ts:166,182`; `legacyStyleConvergence.test.ts:10,26,39` | Don't require CSS for retired tabs/shortcut markup. Report the icon check as a source convention, not proof that every settings tab renders an icon. Keep only one owner for the shared skin, dark Canvas and forced-colors assertions; preserve the old-animation ban. |
| `otterCanvas.interface.test.ts:13`; `otterCanvas.test.ts:248`; `otterCanvas.graph.test.ts:63`; `otterCanvasPreviewLoader.test.ts:73` | Assert fitted bounds, two exact edge endpoints, parsed workflow dependencies/bindings across a real selection boundary, and no reread after abort plus progress of the next queued task. |

## Chromium scenario pass

All seven scenarios reviewed and run in the working tree. Only `managed-settings`
uses an isolated real daemon; the other browser scenarios have controlled HTTP
responses. No native keyboard, WebView2 or physical device is implied.

| Scenario | What the strengthened assertions observe |
| --- | --- |
| Account | Separate principals, credentials, exact reveal request, and completion of a same-principal refresh. |
| Canvas | Exact action route and reference mode, callback, and a newly populated daemon view before unmount. |
| Settings | Read versus write on watermark routes, device CAS and DND requests, and actual applied receipt instead of a fixed delay. |
| Managed Settings | Real daemon settings writes and the consumer/result checks in an isolated profile. |
| Frameworks | Install state and visible framework operation, not just an available card. |
| Virtual Screens | Layout and action assertions at the browser boundary; no real physical display attachment. |
| AI Models | Both capability cards, exact Gateway save, and preserved local tab selection after data refresh (details above). |

## Rust and tooling: additional batches

Review and execution are tracked separately. The per-file notes below describe
selected decisions; an entire crate is not considered reviewed simply because
its binary ran.

| Area | Reviewed and optimized |
| --- | --- |
| Configuration, Workflow Store, Gateway | Configuration HTML checks exact fields; Workflow Store inspects the raw concurrent-write index before any repair; Gateway contract cases run separately. |
| Daemon Surface and Local Art | Surface generation, action fan-out and worker termination; Local Art duplicate execution, signed package/port/confirmation/image boundaries and a valid Live viewer control. Remaining Surface HTTP and native fixtures are not covered by this row. |
| Wall/Live/Projection | Real Wall store reopen and exact image dimensions; independent Projection capacity samples and explicit empty snapshots; exact Live sequence/cursor and WebSocket close rather than accepting read timeout. `projection_delivery_tests.rs:49–73` reads the accepted record **before** retry after restart. |
| Daemon CLI executable | Isolated roots, real SQLite header and contents; Ctrl+Break keeps its process guard and requires separate console evidence. |
| Daemon HTTP and config | `http_body_admission.rs:57,184` reaches the installer-specific validation and keeps only the exact rejection code. `suite/part_25.rs:3,271` uses anonymous health and checks body allocation reuse; `suite/part_10.rs:300,321` scopes help to formatter output and checks UTF-8 byte framing. `suite/part_22.rs:126,274,301,330` keeps public vs admin output, merges managed-claim checks, and reads values after a stale write. |
| Daemon device policy | `connection_policy/tests.rs:93` checks the old password still works; `suite/part_02.rs:274` reads the actual persisted update/removal; `device_pairing_receipt.rs:3` verifies pending/approved bucket and value as well as the field whitelist. |
| Protocol crate | 106 baseline test declarations reviewed at the assertion level. Confirmation size failures must be `Error::Limit`; the challenge must fail on an otherwise valid terminal response. Image requests get a valid positive control before mutation. H.264 uses independently valid syntax at exact byte and NAL limits and verifies post-picture SPS/PPS refusal. Surface DTO cases describe wire shape, not execution atomicity or authorization. |
| CLI / Plugin CLI / Art Store | 61 baseline cases inspected across CLI and store binaries/libraries. The MCP stdio fixture reads both entire request bodies and distinguishes nonempty 202 from generic empty output. ZIP replacement checks independently calculated digest. Store HTTP union, Windows symlink fixture and smoke qualification remain separate. |
| Native desktop wrapper | 66 baseline declarations examined, including a child fixture. Explicit JSON-size error, cache pruning order, read count, and shared TEMP safety tests tightened. The detached workspace passed 64 with one skipped; not an installed-app test. |
| Framework runtime host / Local Channel | The runtime host has 38 baseline declarations. Packaging, redaction, dependency identity, exact outcomes, Surface binding fallback, and remote execution transport admission have independent checks; its workspace passed 36 with two skipped. Local Channel with `server` plus examples passed 20, including certificate bound and probe line-length checks. |
| Tooling | Script tests: 119 passed, four platform skips; strengthened Live Relay, release digest, effective lines and WebView Inspector. The CI command diagnostics and Windows candidate compile wrapper contracts passed separately. |

## Baseline reconciliation

The Rust source census counts baseline declarations in the defining file, not
`include!` sites or nextest registrations. It includes ignored fixtures and
platform-only cases. Renames, merges, and new cases are reconciled against that
baseline; for example, a shared Rust fixture is one declaration even though two
crates include it.

| Baseline scope | Declarations | Files |
| --- | ---: | ---: |
| `crates/` | 751 | 147 |
| Daemon `src/tests/suite/` | 229 | 39 |
| Other daemon `src/tests/` files | 323 | 115 |
| Daemon component-local and executable tests | 280 | 83 |
| Other targets (CLI, Art Store, Tauri, runtime host, shared fixture) | 166 | 33 |
| **Total** | **1,749** | **417** |

Crate review includes `loom_tool_registry` (261), `loom_mcp` (70),
`loom_security` (43), `loom_plugin_security` (29), `loom_local_data` (3),
`loom_core` (2), `loom_capability_runtime` (55), `loom_durable` (25),
`loom_process` (34 including platform-only cases/fixtures), Workflow Runtime
(25), Workflow Store (16), Projection (8), Protocol (106), Gateway (7),
Local Channel (20, including probe examples), and the media/configuration/
performance/embedded UI/Otter Bridge group (47).

The daemon suite's 229 declarations span 39 files; `part_26` and `part_35`
are helper-only. Combining the two managed Tea claim cases in `part_22` leaves
228 declarations, including three opt-in fixtures. The remaining daemon HTTP
review keeps store, HTTP, WS, and native assertions separate: Live
H.264 continuity is not negotiation; expiry is not revocation; reconnection is
not authority renewal. Wall scene acceptance does not establish native display.
Projection local, peer and native checks have different ownership and
persistence boundaries. In Local Art, signed grant admission, runtime execution,
confirmation and native pixels also remain distinct.

Component-local review includes Surface Actions (21), Surface Store (43), the
separately tabulated Surface Resources (15), Otter Canvas (49), Asset Library
and its relay, Wall storage, LAN filters, Bridge and runtime state, Gateway,
terminal relay, and executable tests. The component-local declaration count
increases from 280 to 282: anonymous direct download is separate from authenticated
fallback, and the small-file cap is isolated from large file-backed ZIP handling.
The shared fixture test under `test-support/` observes one compilation callback
for concurrent cold workers and requires a rebuild after on-disk corruption;
it is not a real `rustc` benchmark.

| Baseline case or group | Decision and evidence |
| --- | --- |
| `loom_mcp` stdio fixture | Merge the identical setup for initialization/list/call. Both pages in the cursor fixture now carry different tools, so discarding the first page fails. Leave timeout, cancellation and Windows launch independent. |
| `loom_tool_registry` | Merge fresh-catalog defaults; verify metadata and execution framework independently; keep SemVer numeric ordering, compatibility and digest pins. Verify immutable digest, lockfile version and schema independently. |
| `loom_mcp` package trust | Keep publisher binding separate. Exercise `RequireTrusted` with the same valid signature before and after trust pinning. |
| Native Image, Image I/O, Shared Image | Remove repeated oversized radius input, assert the rejection kind, and keep cancellation/deadline precedence. Check content signature without relying on extension (not JPEG decode). Verify PNG pixels and dimensions and Windows named-mapping access/release from two stores in the same process (not cross-process). |
| Config Store, Embedded UI, Perf | Read actual normalized Tea JSON and assert stale CAS leaves identical bytes. Use extensionless invalid asset paths that could otherwise be accepted by SPA fallback. Exercise both blank fallback and a valid budget override which changes admission. |
| Durable, Workflow, Otter Bridge | Assert SQLite event sequence and contents after concurrent write/reopen, and preserve a terminal run through recovery. The malformed SQLite batch only tests admission, not rollback after a SQL statement. Read Workflow index before any repair and verify inverse pixels; check Otter workflow changes from a reopened store. |
| Surface / Live / Wall admission | Assert exact errors for oversized bodies and GET with a body rather than accepting `read_exact` EOF. Check all returned subscription methods plus request ID, lease digest and release, actual inline PNG bytes and non-symmetric BGRA→RGB pixels. |
| Wall Surface acknowledgements | Test `AwaitingConfirmation` with a current ack, then actual queued work; reject mismatched request identity even when the event ID matches. |
| Surface/HTTP executor | Before checking the other request, establish that the stream really parked or that the partial TCP request was accepted. A blank or malformed invoke is serialized; a well-formed unknown capability still passes concurrent admission and is handled by the route. |
| Asset Library | Require byte delivery before the upstream response completes instead of sending 80 MB with a fixed delay. Check the unchanged anonymous route, authenticated ticket 404 fallback without credential propagation, and exact 8 MiB admission separately. |
| Local Art confirmation and triggers | Check the confirmed PNG against the fixed plugin fixture digest, preserve its terminal reply on cancel, and reject retrieval after cancel. Stop a still-claimed trigger and verify new valid observations do not rearm it; do not reuse a delivery already invalidated by disconnect. |
| Daemon capability and terminal relay | Remove the accidental requirement for chat to be first in the listing. Remove only the command-level image permission while leaving the plugin grant intact. Check gesture replay before the cache fills and accepted relay output after a distinct duplicate submission. |
| Offline peers / Projection Edit | For signed catalog, change only the signature's domain while retaining its payload digest. For Projection Edit, inspect the binding and reopened store before any successful retry. In the HTTP race require the original loser to return object conflict and read back the winning value. The loopback approval test does not cover rejection and is named accordingly. |
| Native and package fixture hygiene | Clear inherited H.264 mode switches not selected by the case. Require the pointer branch for Tile text/scroll. The opt-in complete package test compares the daemon's exact version to the supplied package label and no longer requires a bundled optional framework. A Windows compile is not a run with the native Otter harness or a populated package fixture. |
| Surface smoke fixtures / SDK checks | Cross-check the three fixture scenes' action bindings against unique declared IDs and runtime timeouts. The isolated type check covers the Otter Art declarations/examples; the Python and TypeScript fake-host checks run real template processes, not released packages. |

## Tooling and manual entry points

`scripts/tests/` contains 93 baseline files (58 PowerShell, 13 `.mjs`, five
`.cjs`, one TypeScript, seven Python, and nine JSON inputs). Review script
assertions at their entry points, not by counting every helper as a suite.
Actions/YAML tests verify job wiring and publication inputs; release provenance
checks copy real fixture logs and reject an unbound path or tampered digest.
The pair-compatibility checks are static and do not pair candidates. Release
automation fixtures exercise a mock GitHub client separately from that wiring;
the PowerShell command wrapper starts a real child with controlled output.
Image search and PNG loopback processes supply fixtures to the sample Art runs,
not independent external checks. The Live Relay sample constructor is shared
by three suites and deliberately carries privacy sentinels. The optional Surface
fixture contracts do not exercise uncalled stock-slider or notes interactions.

The manual package and Art checks retain separate value: local Store ID/key
rotation, local signed package/Art runtime execution, native bridge process
cleanup, and mock TLS pairing configuration do not substitute for one another.
Some helper failure branches, particularly external services and opt-in real
package inputs, have source review only.

## Execution boundary

The Windows nextest gate does not validate Linux process isolation. The seven
Chromium scenarios are not native WebView2 or physical input tests; only Managed
Settings uses a real isolated daemon. External service runs, pinned native
cross-application scenarios, physical dual-device operation and packaged-release
smoke require their own evidence. A declaration inventory, script contract, or
ordinary CI run does not establish that a release was published.
