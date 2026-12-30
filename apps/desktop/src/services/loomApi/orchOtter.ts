// Grant, Otter presence and executor health are independent signals. Never infer capacity.
import { orchIssue, orchObject, type OrchSnapshot } from "./orchStatus.ts";

const phases = ["disabled", "offline", "awaiting_consent", "unsupported", "preparing", "installing",
  "connecting", "connected", "updating", "busy", "restored", "failed"] as const;
export const otterBatchLimit = 127;

export interface OtterComputeDevice {
  hostId: string;
  name: string;
  online: boolean;
  enabled: boolean;
  status: typeof phases[number];
  version: string | null;
  issue?: string;
  herdr: boolean;
}

export interface OtterComputeFleet {
  devices: OtterComputeDevice[];
  packageConfigured: boolean;
}

export interface OtterComputeCommand {
  kind: "otter-compute";
  action: "enable" | "disable" | "update";
  deviceIds: readonly string[];
}

export function readOtterFleet(input: unknown): OtterComputeFleet {
  const { devices, packageConfigured } = orchObject(input);
  if (typeof packageConfigured !== "boolean" || !Array.isArray(devices) || devices.length > 4096) {
    throw new Error("Invalid Otter compute inventory");
  }
  const seen = new Set<string>();
  const rows = devices.map(raw => {
    const device = orchObject(raw);
    const { hostId, name, enabled, online, herdr, version, code } = device;
    const status = phases.find(phase => phase === device.status);
    if (typeof hostId !== "string" || !/^[a-zA-Z0-9][a-zA-Z0-9.:_-]{0,127}$/.test(hostId) || seen.has(hostId)
        || typeof name !== "string" || !name.trim() || name.length > 512 || /[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/.test(name)
        || typeof enabled !== "boolean" || typeof online !== "boolean" || typeof herdr !== "boolean"
        || !status || (status === "connected" && !(enabled && online)) || (enabled && status === "disabled")
        || (version !== null && (typeof version !== "string" || !/^\d{1,9}\.\d{1,9}\.\d{1,9}$/.test(version)))
        || (code !== null && typeof code !== "string")) {
      throw new Error("Invalid Otter compute device");
    }
    seen.add(hostId);
    return { hostId, name, enabled, online, herdr, version, status, issue: orchIssue(code) };
  });
  return { devices: rows, packageConfigured };
}

export function otterAllowed(view: OrchSnapshot, device: OtterComputeDevice, action: OtterComputeCommand["action"]) {
  if (!view.owner || !view.otter) return false;
  // Revocation must remain accessible when a device or the package source is unavailable.
  if (action === "disable") return device.enabled;
  if (view.status !== "connected" || !view.otter.packageConfigured || device.status === "unsupported") return false;
  if (action === "enable") return !device.enabled;
  return action === "update" && device.enabled && device.online && device.issue !== "otterDevice"
    && ["connected", "restored", "failed", "busy"].includes(device.status);
}

export function otterBatchAllowed(view: OrchSnapshot, command: OtterComputeCommand, prior: OrchSnapshot = view) {
  const { action, deviceIds } = command;
  if (!deviceIds.length || deviceIds.length > otterBatchLimit || new Set(deviceIds).size !== deviceIds.length) return false;
  const wanted = new Set(deviceIds);
  const priorNames = new Map(prior.otter?.devices.map(d => [d.hostId, d.name]));
  for (const device of view.otter?.devices ?? []) {
    if (!wanted.delete(device.hostId)) continue;
    if (device.name !== priorNames.get(device.hostId) || !otterAllowed(view, device, action)) return false;
  }
  return !wanted.size;
}

export function otterConfirmed(fleet: OtterComputeFleet | undefined, command: OtterComputeCommand) {
  const grants = new Map(fleet?.devices.map(d => [d.hostId, d.enabled]));
  return command.deviceIds.every(id => grants.get(id) === (command.action !== "disable"));
}
