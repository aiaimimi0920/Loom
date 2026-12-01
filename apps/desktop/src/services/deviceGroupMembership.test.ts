import assert from "node:assert/strict";
import test from "node:test";
import {
  applyLocalDeviceGroupSelection,
  canonicalizeGroupMembers,
  partitionDevicesByGroup,
  removeProjectionGroupAndCleanRules,
  resolveCanonicalGroupChoices,
  selectedGroupIdsForLocalDevice,
} from "./deviceGroupMembership.ts";
import type { ProjectionDeviceChoice, ProjectionGroup, ProjectionSettings } from "./loomApi/projectionSettings.ts";
import type { ManagedDeviceGroup } from "./managedDeviceGroups.ts";

const hostGroup: ManagedDeviceGroup = {
  key: "host",
  primary: {
    id: "device-000-local",
    name: "DESKTOP-MVG82SN",
    kind: "computer",
    address: "127.0.0.1",
    approval: "approved",
    createdAt: 1,
    online: true,
    isLocal: true,
  },
  memberIds: ["device-000-local", "device-keyed-host"],
  members: [],
  concreteHost: null,
  staleDuplicateIds: [],
};

const codeGroup: ManagedDeviceGroup = {
  key: "code",
  primary: {
    id: "device-code-1",
    name: "CODE",
    kind: "computer",
    address: "otter://connection",
    approval: "approved",
    createdAt: 2,
    online: false,
  },
  memberIds: ["device-code-1"],
  members: [],
  concreteHost: null,
  staleDuplicateIds: [],
};

const peerChoice: ProjectionDeviceChoice = {
  peerId: "loom-" + "b".repeat(64),
  deviceId: "remote-1",
  name: "StudioB / MacStudio",
};

test("canonical choices deduplicate local host records while preferring keyed Otter identity and keeping peers", () => {
  const choices = resolveCanonicalGroupChoices(
    [hostGroup, codeGroup],
    [{ deviceId: "device-keyed-host", name: "DESKTOP-MVG82SN" }, peerChoice],
  );
  assert.deepEqual(choices, [
    { deviceId: "device-keyed-host", name: "DESKTOP-MVG82SN" },
    { deviceId: "device-code-1", name: "CODE" },
    peerChoice,
  ]);

  const canonicalMembers = canonicalizeGroupMembers(
    [{ deviceId: "device-000-local" }, { deviceId: "device-keyed-host" }, { peerId: peerChoice.peerId, deviceId: "remote-1" }],
    [hostGroup, codeGroup],
    [{ deviceId: "device-keyed-host", name: "DESKTOP-MVG82SN" }, peerChoice],
  );
  assert.deepEqual(canonicalMembers, [
    { deviceId: "device-keyed-host" },
    { peerId: peerChoice.peerId, deviceId: "remote-1" },
  ]);
});

test("multi-group folder partitioning places devices in every assigned group and collects ungrouped devices", () => {
  const groups: ProjectionGroup[] = [
    {
      groupId: "g-main",
      name: "Main Studio",
      members: [{ deviceId: "device-000-local" }, { peerId: peerChoice.peerId, deviceId: "remote-1" }],
    },
    {
      groupId: "g-backup",
      name: "Backup",
      members: [{ deviceId: "device-keyed-host" }],
    },
  ];
  const entries = [{ group: hostGroup }, { group: codeGroup }];
  const partitioned = partitionDevicesByGroup(entries, groups, [peerChoice]);

  assert.equal(partitioned.folders.length, 2);
  assert.equal(partitioned.folders[0].localEntries.length, 1);
  assert.equal(partitioned.folders[0].remoteMembers.length, 1);
  assert.equal(partitioned.folders[0].remoteMembers[0].name, "MacStudio");
  assert.equal(partitioned.folders[0].remoteMembers[0].hubName, "StudioB");
  assert.equal(partitioned.folders[0].totalCount, 2);
  assert.equal(partitioned.folders[1].localEntries.length, 1);
  assert.equal(partitioned.ungroupedEntries.length, 1);
  assert.equal(partitioned.ungroupedEntries[0].group.key, "code");
  assert.deepEqual(selectedGroupIdsForLocalDevice(groups, hostGroup.memberIds), ["g-main", "g-backup"]);
});

test("applying local device group selection updates multi-group membership and group removal cleans rule whitelists", () => {
  const initial: ProjectionGroup[] = [
    {
      groupId: "g-1",
      name: "Group 1",
      members: [{ deviceId: "device-000-local" }, { peerId: peerChoice.peerId, deviceId: "remote-1" }],
    },
    {
      groupId: "g-2",
      name: "Group 2",
      members: [],
    },
  ];

  const updated = applyLocalDeviceGroupSelection(initial, hostGroup.memberIds, "device-keyed-host", ["g-2"]);
  assert.deepEqual(updated[0].members, [{ peerId: peerChoice.peerId, deviceId: "remote-1" }]);
  assert.deepEqual(updated[1].members, [{ deviceId: "device-keyed-host" }]);

  const settings: ProjectionSettings = {
    revision: 3,
    groups: updated,
    rules: [
      {
        deviceId: "device-code-1",
        policy: "confirm",
        whitelist: { devices: [], groups: ["g-1", "g-2"], users: [] },
        blacklist: [],
        blacklistGroups: ["g-1", "g-2"],
      },
    ],
  };
  const cleaned = removeProjectionGroupAndCleanRules(settings, "g-1");
  assert.deepEqual(cleaned.groups.map((item) => item.groupId), ["g-2"]);
  assert.deepEqual(cleaned.rules[0].whitelist.groups, ["g-2"]);
  assert.deepEqual(cleaned.rules[0].blacklistGroups, ["g-2"]);
});
