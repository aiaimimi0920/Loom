// Management operations target registry identities, never name/IP heuristics.
import type { LoomManagedDevice } from "./loomApi/otterTypes.ts";
import type { ManagedDeviceGroup } from "./managedDeviceGroups.ts";

export function registeredDeviceGroups(devices: readonly LoomManagedDevice[]): ManagedDeviceGroup[] {
  return devices.filter((device) => !device.isLocal).map((device) => ({
    key: device.id,
    primary: device,
    members: [device],
    memberIds: [device.id],
    staleDuplicateIds: [],
    concreteHost: null,
  }));
}

export function registeredPendingDevices(devices: readonly LoomManagedDevice[]): LoomManagedDevice[] {
  return [...new Map(devices.filter((device) => !device.isLocal).map((device) => [device.id, device])).values()];
}
