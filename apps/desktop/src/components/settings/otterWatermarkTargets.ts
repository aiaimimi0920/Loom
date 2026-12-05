import { listManagedDevices } from "../../services/loomApi/otter.ts";
import {
  readDeviceWatermark,
  saveDeviceWatermark,
  watermarkErrorKey,
  type WatermarkSnapshot,
} from "../../services/loomApi/otterWatermark.ts";
import type { Watermark } from "./otterWatermarkDraft.ts";

type DeviceState = { id: string } & (
  | { snapshot: WatermarkSnapshot; error?: never }
  | { snapshot?: never; error: string }
);

export function marksEqual(a: Watermark, b: Watermark): boolean {
  return (
    a.enabled === b.enabled &&
    a.pattern === b.pattern &&
    a.position === b.position &&
    a.size === b.size &&
    a.opacity === b.opacity &&
    a.rgb === b.rgb &&
    a.angle === b.angle &&
    a.step[0] === b.step[0] &&
    a.step[1] === b.step[1]
  );
}

export async function listWatermarkTargetIds(baseUrl: string): Promise<string[]> {
  const { devices } = await listManagedDevices(baseUrl);
  return [...new Set(devices.filter((dev) =>
    dev.approval === "approved" && dev.enabled && dev.publicKey && /^[a-zA-Z0-9_-]{1,64}$/.test(dev.id),
  ).map((dev) => dev.id))].sort();
}

async function readTarget(id: string, read: () => Promise<WatermarkSnapshot>, expected?: Watermark): Promise<DeviceState> {
  try {
    const snapshot = await read();
    return expected && !marksEqual(expected, snapshot.mark) ? { id, error: "conflict" } : { id, snapshot };
  } catch (error) {
    return { id, error: watermarkErrorKey(error) ?? "unavailable" };
  }
}

export function loadWatermarkTargets(baseUrl: string, ids: string[]): Promise<DeviceState[]> {
  return Promise.all(ids.map((id) => readTarget(id, () => readDeviceWatermark(baseUrl, id))));
}

export function saveWatermarkTargets(
  baseUrl: string, devices: DeviceState[], mark: Watermark, signal: AbortSignal,
): Promise<DeviceState[]> {
  signal.throwIfAborted();
  return Promise.all(devices.map((device) => {
    const { id, snapshot } = device;
    if (!snapshot) return device;
    // The protocol rejects no-op writes. Re-read before including a device
    // that didn't need a write in the confirmation count.
    return readTarget(id, () => marksEqual(mark, snapshot.mark)
      ? readDeviceWatermark(baseUrl, id)
      : saveDeviceWatermark(baseUrl, id, mark, snapshot, signal), mark);
  }));
}
