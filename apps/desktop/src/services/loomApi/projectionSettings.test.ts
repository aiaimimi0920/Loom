import assert from "node:assert/strict";
import test from "node:test";
import { setLanguage } from "../../i18n/index.ts";
import { loadProjectionSettings, parseProjectionSettings, projectionDeviceKey, projectionGroupNameError, saveProjectionSettings } from "./projectionSettings.ts";

const peerId = "loom-" + "a".repeat(64);
test("group name limit counts UTF-8 bytes and rejects blank edits or control characters", (context) => {
  context.after(() => setLanguage("en"));
  assert.equal(projectionGroupNameError("\u6d4b".repeat(42) + "ab"), "");
  assert.match(projectionGroupNameError("\u6d4b".repeat(43)), /128 UTF-8 bytes/);
  assert.match(projectionGroupNameError("  "), /cannot be empty/);
  assert.match(projectionGroupNameError("Team" + String.fromCharCode(127)), /control characters/);
  setLanguage("zh-Hans");
  assert.match(projectionGroupNameError("  "), /\u8bbe\u5907\u7ec4\u540d\u79f0/);
});
const document = { storageVersion: 1, revision: 4,
  groups: [{ groupId: "team", name: "Team", members: [{ deviceId: "same" }, { peerId, deviceId: "same" }] }],
  rules: [{ deviceId: "receiver", policy: "reject", whitelist: { devices: [], groups: ["team"], users: [] }, blacklist: [], blacklistGroups: ["team"] }],
};
test("settings directory preserves local and foreign identities with partial peers", async (context) => {
  context.mock.method(globalThis, "fetch", async () => Response.json({ ...document, peerDirectory: { status: "partial" },
    targets: [{ route: "shared_loom", deviceId: "same", name: "Local" },
      { route: "offline_peer", deviceId: "opaque", remoteDeviceId: "same", peerId, peerName: "Peer", name: "Remote" }] }));
  const result = await loadProjectionSettings("http://localhost:8765");
  assert.equal(result.directoryStatus, "partial");
  assert.deepEqual(result.devices, [
    { deviceId: "same", name: "Local" },
    { deviceId: "same", peerId, name: "Peer / Remote" },
  ]);
  assert.notEqual(projectionDeviceKey(result.devices[0]), projectionDeviceKey(result.devices[1]));
  assert.deepEqual(result.settings.groups, document.groups);
});
test("settings save sends only revisioned administrative fields", async (context) => {
  let sent: unknown;
  context.mock.method(globalThis, "fetch", async (url: string, options: RequestInit) => {
    assert.equal(new URL(url).pathname, "/v1/projection-settings");
    assert.equal(options.method, "PUT"); sent = JSON.parse(String(options.body));
    return Response.json({ ...document, revision: 5 });
  });
  const result = await saveProjectionSettings("http://localhost:8765", parseProjectionSettings(document));
  assert.equal(result.revision, 5);
  assert.deepEqual(sent, { expectedRevision: 4, groups: document.groups, rules: document.rules });
});
test("invalid settings versions, duplicate rules and oversized groups are rejected", () => {
  const groups = [document.groups[0], ...Array.from({ length: 32 }, (_, index) => ({
    ...document.groups[0], groupId: `group-${index}`,
  }))];
  const atLimit = groups.slice(0, 32);
  assert.deepEqual(parseProjectionSettings({ ...document, groups: atLimit }).groups, atLimit);
  for (const value of [{ ...document, storageVersion: 2 }, { ...document, revision: Number.MAX_SAFE_INTEGER + 1 },
    { ...document, rules: [document.rules[0], document.rules[0]] }, { ...document, groups },
    { ...document, rules: [{ ...document.rules[0], policy: "allow_all" }] }]) {
    assert.throws(() => parseProjectionSettings(value));
  }
});
