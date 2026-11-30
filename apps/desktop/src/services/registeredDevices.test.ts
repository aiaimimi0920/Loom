import assert from "node:assert/strict";
import test from "node:test";
import type { LoomManagedDevice } from "./loomApi/otterTypes.ts";
import { registeredDeviceGroups, registeredPendingDevices } from "./registeredDevices.ts";

const device = (id: string, extra: Partial<LoomManagedDevice> = {}): LoomManagedDevice => ({
  id, name: "Shared name", kind: "computer", address: "192.168.1.10",
  approval: "approved", createdAt: 1, enabled: true, ...extra,
});

test("management identities never merge by name, IP, or local Otter address", () => {
  const rows = [
    device("local", { isLocal: true }),
    device("one"),
    device("two"),
    device("otter-one", { address: "otter://local" }),
    device("otter-two", { address: "otter://local" }),
  ];
  const groups = registeredDeviceGroups(rows);
  assert.deepEqual(groups.map((group) => group.key), ["one", "two", "otter-one", "otter-two"]);
  for (const group of groups) {
    assert.deepEqual(group.memberIds, [group.primary.id]);
    assert.deepEqual(group.members, [group.primary]);
    assert.deepEqual(group.staleDuplicateIds, []);
  }
});

test("pending approval deduplicates exact IDs only and keeps same-name requests", () => {
  const one = device("one", { approval: "pending" });
  const two = device("two", { approval: "pending" });
  assert.deepEqual(registeredPendingDevices([one, two, one, device("local", { isLocal: true })]), [one, two]);
});
