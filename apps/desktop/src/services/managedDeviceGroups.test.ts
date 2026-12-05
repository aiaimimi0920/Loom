import assert from "node:assert/strict";
import test from "node:test";
import type { LoomManagedDevice } from "./loomApi/otterTypes.ts";
import {
  deduplicatePendingDevices,
  extractConcreteDeviceHost,
  findManagedDeviceGroup,
  formatManagedDeviceAddress,
  groupDevicesForWallWorkbench,
  groupManagedDevices,
  selectCanonicalOtterLocaleDevices,
} from "./managedDeviceGroups.ts";

const makeDevice = (overrides: Partial<LoomManagedDevice> & { id: string; name: string }): LoomManagedDevice => ({
  kind: "computer",
  address: "otter://connection",
  approval: "approved",
  createdAt: 1_000,
  enabled: true,
  online: false,
  ...overrides,
});

test("same-named pending and approved peers are independent management targets", () => {
  const local = makeDevice({ id: "local", name: "Studio", isLocal: true });
  const explicit = makeDevice({ id: "local-otter", name: "Studio", address: "otter://local" });
  const a = makeDevice({ id: "peer-a", name: "Studio", address: "hook://Studio" });
  const b = makeDevice({ id: "peer-b", name: "studio" });
  const devices = [local, explicit, a, b];
  assert.deepEqual(findManagedDeviceGroup(devices, "peer-a")?.memberIds, ["peer-a"]);
  assert.deepEqual(findManagedDeviceGroup(devices, "peer-b")?.memberIds, ["peer-b"]);
  assert.deepEqual(
    groupDevicesForWallWorkbench(devices).find(group => group.isLocalHost)?.memberIds,
    ["local-otter", "local"],
  );
  assert.deepEqual(new Set(deduplicatePendingDevices([a, b]).map(device => device.id)), new Set(["peer-a", "peer-b"]));
});

test("extractConcreteDeviceHost ignores companion transport schemes and normalizes loopback", () => {
  assert.equal(extractConcreteDeviceHost("otter://local"), null);
  assert.equal(extractConcreteDeviceHost("otter://connection"), null);
  assert.equal(extractConcreteDeviceHost("hook://STUDIO-PC"), null);
  assert.equal(extractConcreteDeviceHost("127.0.0.1:8765"), "loopback");
  assert.equal(extractConcreteDeviceHost("http://localhost:8765/ui"), "loopback");
  assert.equal(extractConcreteDeviceHost("[::1]:8766"), "loopback");
  assert.equal(extractConcreteDeviceHost("https://192.168.15.20:8766"), "192.168.15.20");
  assert.equal(extractConcreteDeviceHost("192.168.1.36"), "192.168.1.36");
});

test("groupManagedDevices groups explicit local records but never attaches a remote address to the local group", () => {
  const devices: LoomManagedDevice[] = [
    makeDevice({ id: "device-000-local", name: "STUDIO-PC", address: "127.0.0.1:8765", isLocal: true, online: true }),
    makeDevice({ id: "dev-old-local", name: "STUDIO-PC", address: "otter://local", createdAt: 100, online: false }),
    makeDevice({
      id: "dev-active-local",
      name: "studio-pc ",
      address: "otter://local",
      createdAt: 300,
      lastSeenAt: 900,
      online: true,
    }),
    makeDevice({
      id: "dev-stale-conn",
      name: "STUDIO-PC",
      address: "192.168.15.20:8766",
      createdAt: 200,
      online: false,
    }),
  ];

  const groups = groupManagedDevices(devices);
  assert.equal(groups.length, 2);
  assert.equal(groups[0].primary.id, "dev-active-local");
  assert.equal(groups[0].primary.online, true);
  assert.equal(groups[0].primary.address, "otter://local");
  assert.deepEqual(groups[0].memberIds, ["dev-active-local", "dev-old-local"]);
  assert.equal(findManagedDeviceGroup(devices, "dev-old-local")?.primary.id, "dev-active-local");
  assert.deepEqual(groups[1].memberIds, ["dev-stale-conn"]);
});

test("groupManagedDevices merges legacy Otter Native local registration with hostname local registration while keeping remote machine separate", () => {
  const devices: LoomManagedDevice[] = [
    makeDevice({ id: "device-000-local", name: "DESKTOP-MVG82SN", address: "127.0.0.1:8765", isLocal: true, online: true }),
    makeDevice({ id: "legacy-local", name: "Otter Native", address: "otter://local", createdAt: 100, online: false }),
    makeDevice({ id: "host-local-1", name: "DESKTOP-MVG82SN", address: "otter://local", createdAt: 200, online: false }),
    makeDevice({ id: "host-local-2", name: "DESKTOP-MVG82SN", address: "otter://local", createdAt: 300, online: false }),
    makeDevice({ id: "remote-code", name: "CODE", address: "otter://connection", createdAt: 150, online: false }),
  ];

  const groups = groupManagedDevices(devices);
  assert.equal(groups.length, 2);
  assert.deepEqual(groups.map((group) => group.primary.name), ["CODE", "DESKTOP-MVG82SN"]);
  const localGroup = groups.find((group) => group.primary.name === "DESKTOP-MVG82SN");
  assert.ok(localGroup);
  assert.equal(localGroup.primary.id, "host-local-2");
  assert.deepEqual(localGroup.memberIds, ["host-local-2", "host-local-1", "legacy-local"]);
});

test("groupManagedDevices keeps same-named devices separate when concrete network hosts differ", () => {
  const devices: LoomManagedDevice[] = [
    makeDevice({ id: "ipad-a", name: "iPad", kind: "tablet", address: "192.168.1.36", online: true }),
    makeDevice({ id: "ipad-b", name: "iPad", kind: "tablet", address: "192.168.1.37", online: false }),
  ];

  const groups = groupManagedDevices(devices);
  assert.equal(groups.length, 2);
  assert.deepEqual(groups.map((group) => group.primary.id), ["ipad-a", "ipad-b"]);
});

test("deduplicatePendingDevices keeps newest repeat of the same registry ID", () => {
  const pending: LoomManagedDevice[] = [
    makeDevice({ id: "req-2", name: "WORK-PC", address: "hook://WORK-PC", approval: "pending", createdAt: 100 }),
    makeDevice({ id: "req-2", name: "work-pc", address: "otter://connection", approval: "pending", createdAt: 250 }),
    makeDevice({ id: "req-other", name: "TABLET-1", kind: "tablet", approval: "pending", createdAt: 150 }),
  ];

  const deduped = deduplicatePendingDevices(pending);
  assert.deepEqual(deduped.map((item) => item.id), ["req-2", "req-other"]);
  assert.equal(deduped[0].createdAt, 250);
});

test("selectCanonicalOtterLocaleDevices removes synthetic local host and picks active locale receiver", () => {
  const devices: LoomManagedDevice[] = [
    makeDevice({ id: "device-000-local", name: "STUDIO-PC", address: "127.0.0.1:8765", isLocal: true, online: true }),
    makeDevice({ id: "disabled-pc", name: "DISABLED-PC", enabled: false, online: false }),
    makeDevice({ id: "stale-otter", name: "STUDIO-PC", address: "otter://local", online: false, locale: null }),
    makeDevice({
      id: "live-otter",
      name: "STUDIO-PC",
      address: "otter://local",
      online: true,
      locale: {
        language: "zh-Hans",
        revision: 3,
        supportedLanguages: ["en", "zh-Hans"],
        active: true,
        receiverGeneration: "gen-1",
        reportedAt: 500,
        request: null,
      },
    }),
  ];

  const canonical = selectCanonicalOtterLocaleDevices(devices);
  assert.equal(canonical.length, 1);
  assert.equal(canonical[0].id, "live-otter");
  assert.equal(canonical[0].locale?.active, true);
  assert.equal(
    formatManagedDeviceAddress("otter://local", { localOtter: "Local Otter", otterSession: "Otter connection" }),
    "Local Otter",
  );
  assert.equal(
    formatManagedDeviceAddress("hook://STUDIO-PC", { localOtter: "Local Otter", otterSession: "Otter connection" }),
    "Otter connection",
  );
  assert.equal(
    formatManagedDeviceAddress("192.168.1.50:8766", { localOtter: "Local Otter", otterSession: "Otter connection" }),
    "192.168.1.50:8766",
  );
});

test("groupDevicesForWallWorkbench binds synthetic local host ID to local Otter group and falls back when unpaired", () => {
  const pairedDevices: LoomManagedDevice[] = [
    makeDevice({ id: "device-000-local", name: "DESKTOP-MVG82SN", address: "127.0.0.1:8765", isLocal: true, online: true }),
    makeDevice({ id: "dev-local-otter", name: "DESKTOP-MVG82SN", address: "otter://local", online: false }),
    makeDevice({ id: "dev-remote-code", name: "CODE", address: "otter://connection", online: false }),
  ];

  const workbench = groupDevicesForWallWorkbench(pairedDevices);
  assert.equal(workbench.length, 2);
  const localEntry = workbench.find((group) => group.primary.id === "dev-local-otter");
  assert.ok(localEntry);
  assert.equal(localEntry.primary.online, true);
  assert.deepEqual(localEntry.memberIds, ["dev-local-otter", "device-000-local"]);
  const remoteEntry = workbench.find((group) => group.primary.id === "dev-remote-code");
  assert.ok(remoteEntry);
  assert.deepEqual(remoteEntry.memberIds, ["dev-remote-code"]);

  const freshInstall = groupDevicesForWallWorkbench([
    makeDevice({ id: "device-000-local", name: "DESKTOP-MVG82SN", address: "127.0.0.1:8765", isLocal: true, online: true }),
  ]);
  assert.equal(freshInstall.length, 1);
  assert.equal(freshInstall[0].primary.id, "device-000-local");
  assert.deepEqual(freshInstall[0].memberIds, ["device-000-local"]);
});
