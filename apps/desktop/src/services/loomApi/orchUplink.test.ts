// Verify wire, target and authorization boundaries without a daemon or network.
import assert from "node:assert/strict";
import test from "node:test";
import { matchesSettingsEntry, SETTINGS_SEARCH_CATALOG } from "../../components/settings/settingsCatalog.ts";
import { uiTextFor } from "../../i18n/index.ts";
import { otterAllowed, otterBatchAllowed, otterConfirmed, readOtterFleet } from "./orchOtter.ts";
import { orchAllowed, orchCompute, orchControl, orchOrigin, orchPackageIssue, orchPathIssue } from "./orchStatus.ts";
import { localOrchTarget, orchFailure, readOrch, submitOrch } from "./orchUplink.ts";

const local = "http://127.0.0.1:18765";
const audience = "https://orch.example.org";
const enrolled = {
  status: "connected", signedIn: true, canExecute: true, wsConnected: true, audience,
  loomId: `loom-${"a".repeat(64)}`, workspace: "b".repeat(64), bindingVersion: 4, enrollmentGeneration: 8,
};
const disabled = { status: "disabled", localPlatform: "windows-x86_64", packageConfigured: true };
const enable = { kind: "compute-enable", projectsRoot: "C:/Approved" } as const;
const signal = new AbortController().signal;
const device = { hostId: "device-a", name: "Office", online: true, enabled: false, status: "disabled", version: null, code: null, herdr: false };
const fleet = { devices: [device, { ...device, hostId: "device-b" }], packageConfigured: true };
const grant = { kind: "otter-compute", action: "enable", deviceIds: ["device-b", "device-a"] } as const;

test("settings search exposes only the static bilingual Orch entry", () => {
  const entry = SETTINGS_SEARCH_CATALOG.find(item => item.id === "loom-orch");
  assert.ok(entry && entry.category === "network" && entry.app === "loom");
  for (const query of ["compute", "orchestrator", "herdr", "otter", uiTextFor("zh-Hans", "settings.orch.otter.title").toLowerCase(),
    uiTextFor("zh-Hans", entry.titleKey).toLowerCase()]) {
    assert.ok(matchesSettingsEntry(entry, query));
  }
});

test("Otter device grants do not imply capacity; missing package or connectivity never block revocation", () => {
  const read = (fields: object) => readOtterFleet({ ...fleet, devices: [{ ...device, ...fields }] });
  for (const invalid of [{ hostId: "//bad" }, { name: "\u202eSecret" }, { version: "10" }, { herdr: null },
    { status: "connected" }, { enabled: "true" }, { status: "unknown" }, { online: 1 }, { code: {} }]) {
    assert.throws(() => read(invalid));
  }
  assert.throws(() => readOtterFleet({ ...fleet, devices: [device, device] }));
  assert.throws(() => readOtterFleet({ ...fleet, packageConfigured: 1 }));
  const view = { ...orchControl(enrolled), baseUrl: local, otter: readOtterFleet(fleet) };
  assert.ok(otterBatchAllowed(view, grant));
  assert.ok(!otterConfirmed(view.otter, grant));
  for (const deviceIds of [[], ["device-a", "device-a"], ["device-c"]]) {
    assert.ok(!otterBatchAllowed(view, { ...grant, deviceIds }));
  }
  const many = Array.from({ length: 128 }, (_, i) => ({ ...device, hostId: `device-${i}` }));
  const large = { ...view, otter: readOtterFleet({ ...fleet, devices: many }) };
  assert.ok(!otterBatchAllowed(large, { ...grant, deviceIds: many.map(d => d.hostId) }));
  for (const status of ["offline", "awaiting_consent", "unsupported", "preparing", "installing", "connecting", "connected",
    "updating", "busy", "restored", "failed"]) {
    const otter = read({ enabled: true, status, online: status !== "offline", code: "secret", token: "secret" });
    assert.ok(!JSON.stringify(otter).includes("secret"));
    const row = otter.devices[0]!;
    assert.ok(!otterAllowed({ ...view, otter }, row, "enable"));
    assert.equal(otterAllowed({ ...view, otter }, row, "update"), ["busy", "connected", "restored", "failed"].includes(status));
    const halted = { ...view, status: "halted" as const, otter: { ...otter, packageConfigured: false } };
    assert.ok(otterAllowed(halted, row, "disable"));
    assert.ok(!otterAllowed(halted, row, "update"));
    assert.ok(!otterAllowed({ ...halted, owner: undefined }, row, "disable"));
  }
  const denied = read({ enabled: true, status: "failed", code: "orch_otter_device_denied" });
  assert.equal(denied.devices[0]?.issue, "otterDevice");
  assert.ok(!otterAllowed({ ...view, otter: denied }, denied.devices[0]!, "update"));
  assert.equal(read({ code: "orch_package_signature_invalid" }).devices[0]?.issue, "verification");
  assert.equal(orchFailure(new Error("HTTP 403: orch_otter_pair_invalid"), "unconfirmed"), "otterRelay");
});

test("origins cannot carry credentials, paths or private endpoints; grants stay local", () => {
  assert.equal(orchOrigin("  https://ORCH.example.org:443/  "), audience);
  for (const input of ["http://orch.example.org", "https://127.1", "https://[::1]", "https://10.0.0.1",
    "https://user:pass@orch.example.org", `${audience}/v1`, `${audience}/..`, `${audience}?secret`, `${audience}#`]) {
    assert.equal(orchOrigin(input), undefined);
  }
  const win = disabled.localPlatform;
  assert.equal(orchPathIssue(win, "C:\\Approved\\", "C:/Local/herdr.toml"), undefined);
  for (const root of ["C:/", "C:/Approved/../Other", "Z:/Approved", "//server/share", "relative"]) {
    assert.equal(orchPathIssue(win, root, ""), "projects");
  }
  assert.equal(orchPathIssue(win, "C:/Approved/", "c:\\APPROVED\\herdr.toml"), "herdr");
  assert.equal(orchPathIssue("linux-x86_64", "/srv/projects", "/srv/herdr.toml"), "herdr");
  assert.equal(orchPathIssue("linux-x86_64", "/srv/projects", ""), undefined);
});

test("control and compute stay distinct, fail closed on incomplete evidence and suppress unknown fields", () => {
  assert.throws(() => orchControl({ ...enrolled, wsConnected: false }));
  assert.throws(() => orchControl({ ...enrolled, bindingVersion: 0 }));
  assert.throws(() => orchCompute({ ...disabled, status: "secret" }));
  const control = orchControl({ ...enrolled, nodeToken: "secret", label: "secret" });
  assert.ok(!JSON.stringify(control).includes("secret"));
  const status = (fields: object) => ({ ...control, baseUrl: local, compute: orchCompute(fields) });
  assert.ok(orchAllowed(status(disabled), "compute-enable"));
  assert.ok(orchAllowed(status({ ...disabled, status: "failed", updateStatus: "recovering" }), "compute-enable"));
  assert.ok(!orchAllowed({ ...status({ ...disabled, status: "stopping" }), status: "enrolled" }, "connect"));
  for (const obsolete of [{ packageConfigured: undefined }, { packageConfigured: false }, { packageConfigured: "true" },
    { localPlatform: undefined }, { localPlatform: "linux-mips" }]) {
    const view = status({ ...disabled, ...obsolete });
    assert.ok(orchPackageIssue(view.compute));
    assert.ok(!orchAllowed(view, "compute-enable"));
    assert.ok(!orchAllowed(status({ ...disabled, ...obsolete, status: "connected", canUpdate: true }), "compute-update"));
  }
  for (const phase of ["checking", "draining", "switching", "recovering", "current", "restored", "failed", "busy"]) {
    const view = status({ ...disabled, status: "connected", updateStatus: phase, updateError: "secret", canUpdate: true });
    assert.equal(orchAllowed(view, "compute-update"), ["current", "restored", "failed", "busy"].includes(phase));
    assert.ok(!orchAllowed(view, "compute-enable"));
    assert.ok(!JSON.stringify(view).includes("secret"));
  }
  assert.equal(orchFailure(new Error("private path: secret"), "read"), "read");
  assert.equal(orchFailure(new Error("HTTP 400: orch_projects_invalid"), "unconfirmed"), "projects");
  for (const [code, issue] of Object.entries({
    orch_herdr_not_ready: "herdrStartup", orch_node_credentials_failed: "identity",
    orch_node_exited: "startup", orch_welcome_timeout: "startup",
  })) {
    assert.equal(status({ ...disabled, status: "failed", code }).compute?.issue, issue);
  }
});

test("only local native sessions use the Orch routes; mutations cannot cross registration or daemon changes", async t => {
  const globals = ["window", "isTauri", "__TAURI_INTERNALS__"].map(key => ({
    key, exists: Reflect.has(globalThis, key), value: Reflect.get(globalThis, key),
  }));
  t.after(() => {
    for (const { key, exists, value } of globals) {
      if (exists) Reflect.set(globalThis, key, value);
      else Reflect.deleteProperty(globalThis, key);
    }
  });
  const requests: string[] = [];
  const posted: unknown[] = [];
  let profile = { mode: "local", activeUrl: local };
  let control: object = enrolled;
  let otter: object = fleet;
  let ack: object = {};
  let beforeStatus = () => {};
  const invoke = async (cmd: string, args: { path: string; baseUrl: string; body?: object }) => {
    if (cmd === "get_loom_connection_profile") return profile;
    assert.equal(args.baseUrl, local);
    requests.push(args.path);
    if (cmd === "post_loom_daemon_json") {
      posted.push(args.body);
      if (args.path === "/v1/orch-uplink/otter-compute") return ack;
      return { status: "preparing" };
    }
    assert.equal(cmd, "get_loom_daemon_json");
    if (args.path === "/v1/orch-uplink/compute-status") return disabled;
    if (args.path === "/v1/orch-uplink/otter-compute") return otter;
    assert.equal(args.path, "/v1/orch-uplink/status");
    beforeStatus();
    return control;
  };
  Reflect.set(globalThis, "window", globalThis);
  Reflect.set(globalThis, "__TAURI_INTERNALS__", { invoke });
  Reflect.set(globalThis, "isTauri", false);
  await assert.rejects(readOrch(local, signal), /localOnly/);
  Reflect.set(globalThis, "isTauri", true);
  for (const bad of ["http://remote:18765", "http://127.0.0.1:0", "http://localhost:99999", `${local}/ui`, `${local}?k`, `${local}@evil.net`]) {
    assert.ok(!localOrchTarget(bad));
  }
  profile = { mode: "remote", activeUrl: local };
  await assert.rejects(readOrch(local, signal), /localOnly/);
  profile = { mode: "local", activeUrl: "http://127.0.0.1:18766" };
  await assert.rejects(readOrch(local, signal), /localOnly/);
  assert.deepEqual(requests, []);
  profile = { mode: "local", activeUrl: local };
  for (const status of ["signed_out", "unregistered"]) {
    control = { status, signedIn: status !== "signed_out", canExecute: false };
    const view = await readOrch(local, signal);
    assert.equal(view.status, status);
    assert.equal(orchAllowed(view, "connect"), status === "unregistered");
    assert.ok(!orchAllowed(view, "compute-enable"));
  }
  assert.deepEqual(requests, Array(2).fill("/v1/orch-uplink/status"));
  control = enrolled;
  const prior = await readOrch(local, signal);
  assert.equal(prior.otter?.devices.length, 2);
  await assert.rejects(submitOrch(`${local}/`, prior, enable, signal), /changed/);
  for (const patch of [{ loomId: `loom-${"c".repeat(64)}` }, { audience: "https://other.example.org" },
    { workspace: "d".repeat(64) }, { bindingVersion: 6 }, { enrollmentGeneration: 9 }]) {
    control = { ...enrolled, ...patch };
    await assert.rejects(submitOrch(local, prior, enable, signal), /changed/);
    await assert.rejects(submitOrch(local, prior, grant, signal), /changed/);
  }
  control = enrolled;
  const cancel = new AbortController();
  beforeStatus = () => cancel.abort();
  await assert.rejects(submitOrch(local, prior, enable, cancel.signal), { name: "AbortError" });
  beforeStatus = () => { profile = { mode: "remote", activeUrl: local }; };
  await assert.rejects(submitOrch(local, prior, enable, signal), /localOnly/);
  profile = { mode: "local", activeUrl: local };
  await assert.rejects(submitOrch(local, prior, grant, signal), /localOnly/);
  assert.deepEqual(posted, []);
  beforeStatus = () => {};
  profile = { mode: "local", activeUrl: local };
  const extra = { ...enable, herdrConfig: " ", origin: "secret", publicKey: "secret", nodeToken: "secret" };
  await submitOrch(local, prior, extra, signal);
  assert.deepEqual(posted, [{ projectsRoot: enable.projectsRoot }]);
  assert.equal(requests.at(-1), "/v1/orch-uplink/compute-enable");

  otter = {};
  const legacy = await readOrch(local, signal);
  assert.ok(orchAllowed(legacy, "compute-enable") && legacy.otter === undefined);
  await assert.rejects(submitOrch(local, legacy, grant, signal), /changed/);
  for (const changed of [{ ...fleet, devices: [device] }, { ...fleet, packageConfigured: false },
    { ...fleet, devices: [{ ...device, name: "Replacement" }, fleet.devices[1]] }]) {
    otter = changed;
    await assert.rejects(submitOrch(local, prior, grant, signal), /changed/);
  }
  assert.equal(posted.length, 1);
  otter = fleet;
  ack = { ...fleet, devices: [{ ...device, enabled: true, status: "awaiting_consent" }] };
  await assert.rejects(submitOrch(local, prior, grant, signal), /unconfirmed/);
  assert.equal(posted.length, 2);
  ack = { ...fleet, devices: fleet.devices.map(d => ({ ...d, enabled: true, status: "awaiting_consent" })) };
  const expanded = { ...grant, projectsRoot: "secret", packageUrl: "secret", token: "secret", herdrConfig: "secret" };
  await submitOrch(local, prior, expanded, signal);
  assert.deepEqual(posted.slice(1), Array(2).fill({ action: "enable", deviceIds: grant.deviceIds }));
  assert.equal(requests.at(-1), "/v1/orch-uplink/otter-compute");
});
