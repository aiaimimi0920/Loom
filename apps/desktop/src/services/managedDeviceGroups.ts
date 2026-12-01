// Logical device grouping and canonicalization so multi-key/multi-channel records of one host do not appear as duplicate devices.
import type { LoomManagedDevice } from "./loomApi/otterTypes.ts";

export interface ManagedDeviceGroup {
  key: string;
  primary: LoomManagedDevice;
  members: LoomManagedDevice[];
  memberIds: string[];
  staleDuplicateIds: string[];
  concreteHost: string | null;
  isLocalHost?: boolean;
}

export function normalizeManagedDeviceName(name: string): string {
  return name.trim().toLowerCase();
}

export function isLocalOtterAddress(address: string): boolean {
  return address.trim().toLowerCase() === "otter://local";
}

function isGenericOtterFallbackName(name: string): boolean {
  const normalized = normalizeManagedDeviceName(name);
  return normalized === "otter native" || normalized === "otter";
}

export function extractConcreteDeviceHost(address: string): string | null {
  const trimmed = address.trim();
  if (!trimmed) return null;
  const lower = trimmed.toLowerCase();
  if (lower.startsWith("otter://") || lower.startsWith("hook://")) {
    return null;
  }
  const withoutScheme = lower.replace(/^(?:https?|wss?):\/\//, "");
  const authority = withoutScheme.split("/")[0]?.trim() ?? "";
  if (!authority) return null;
  let host = authority;
  if (authority.startsWith("[")) {
    const end = authority.indexOf("]");
    host = end > 1 ? authority.slice(1, end) : "";
  } else if (authority.indexOf(":") === authority.lastIndexOf(":") && authority.includes(":")) {
    host = authority.split(":")[0] ?? "";
  }
  const normalized = host.trim();
  if (!normalized) return null;
  if (normalized === "127.0.0.1" || normalized === "::1" || normalized === "localhost") {
    return "loopback";
  }
  return normalized;
}

function concreteHostsConflict(left: string | null, right: string | null): boolean {
  return left !== null && right !== null && left !== right;
}

function compareDeviceCandidatePriority(left: LoomManagedDevice, right: LoomManagedDevice): number {
  const onlineDiff = Number(Boolean(right.online)) - Number(Boolean(left.online));
  if (onlineDiff !== 0) return onlineDiff;
  const enabledDiff = Number(right.enabled ?? true) - Number(left.enabled ?? true);
  if (enabledDiff !== 0) return enabledDiff;
  const localeDiff = Number(Boolean(right.locale?.active)) - Number(Boolean(left.locale?.active));
  if (localeDiff !== 0) return localeDiff;
  const namedDiff =
    Number(!isGenericOtterFallbackName(right.name)) - Number(!isGenericOtterFallbackName(left.name));
  if (namedDiff !== 0) return namedDiff;
  const seenDiff = (right.lastSeenAt ?? 0) - (left.lastSeenAt ?? 0);
  if (seenDiff !== 0) return seenDiff;
  const createdDiff = (right.createdAt ?? 0) - (left.createdAt ?? 0);
  if (createdDiff !== 0) return createdDiff;
  return left.id.localeCompare(right.id);
}

interface InternalDeviceGroup extends ManagedDeviceGroup {
  isLocalOtter: boolean;
  knownNames: Set<string>;
}

export function groupManagedDevices(devices: readonly LoomManagedDevice[]): ManagedDeviceGroup[] {
  const localHost = devices.find((device) => Boolean(device.isLocal));
  const localHostNormName = localHost ? normalizeManagedDeviceName(localHost.name) : null;
  const candidates = devices.filter((device) => !device.isLocal).slice().sort(compareDeviceCandidatePriority);
  const groups: InternalDeviceGroup[] = [];

  for (const device of candidates) {
    const normalizedName = normalizeManagedDeviceName(device.name);
    const concreteHost = extractConcreteDeviceHost(device.address);
    const deviceIsLocalOtter =
      isLocalOtterAddress(device.address) ||
      (localHostNormName !== null &&
        device.kind === "computer" &&
        normalizedName === localHostNormName &&
        (concreteHost === null || concreteHost === "loopback"));

    const existing = groups.find(
      (group) =>
        (group.isLocalOtter && deviceIsLocalOtter) ||
        (group.primary.kind === device.kind &&
          group.knownNames.has(normalizedName) &&
          !concreteHostsConflict(group.concreteHost, concreteHost)),
    );
    if (!existing) {
      const knownNames = new Set<string>([normalizedName]);
      if (deviceIsLocalOtter && localHostNormName) {
        knownNames.add(localHostNormName);
      }
      const displayName =
        deviceIsLocalOtter && isGenericOtterFallbackName(device.name) && localHost?.name.trim()
          ? localHost.name.trim()
          : device.name;
      groups.push({
        key: device.id,
        primary: { ...device, name: displayName, enabled: device.enabled ?? true },
        members: [device],
        memberIds: [device.id],
        staleDuplicateIds: [],
        concreteHost,
        isLocalOtter: deviceIsLocalOtter,
        knownNames,
      });
      continue;
    }
    existing.members.push(device);
    existing.memberIds.push(device.id);
    existing.knownNames.add(normalizedName);
    if (deviceIsLocalOtter) {
      existing.isLocalOtter = true;
      if (localHostNormName) {
        existing.knownNames.add(localHostNormName);
      }
    }
    if (!device.online) {
      existing.staleDuplicateIds.push(device.id);
    }
    if (existing.concreteHost === null && concreteHost !== null) {
      existing.concreteHost = concreteHost;
    }
    const anyOnline = existing.members.some((member) => Boolean(member.online));
    const anyEnabled = existing.members.some((member) => member.enabled ?? true);
    const preferredName = isGenericOtterFallbackName(existing.primary.name)
      ? existing.members.find((member) => !isGenericOtterFallbackName(member.name))?.name ??
        (existing.isLocalOtter && localHost?.name.trim() ? localHost.name.trim() : existing.primary.name)
      : existing.primary.name;
    const preferredAddress =
      extractConcreteDeviceHost(existing.primary.address) !== null
        ? existing.primary.address
        : existing.members.find((member) => extractConcreteDeviceHost(member.address) !== null)?.address ??
          existing.primary.address;
    existing.primary = {
      ...existing.primary,
      name: preferredName,
      online: anyOnline,
      enabled: anyEnabled,
      address: preferredAddress,
    };
  }

  return groups
    .map(({ isLocalOtter, knownNames: _names, ...publicGroup }) => ({
      ...publicGroup,
      ...(isLocalOtter ? { isLocalHost: true } : {}),
    }))
    .sort(
      (left, right) =>
        Number(Boolean(right.primary.online)) - Number(Boolean(left.primary.online)) ||
        left.primary.name.localeCompare(right.primary.name),
    );
}

export function groupDevicesForWallWorkbench(devices: readonly LoomManagedDevice[]): ManagedDeviceGroup[] {
  const groups = groupManagedDevices(devices);
  const localHost = devices.find((device) => Boolean(device.isLocal));
  if (!localHost) {
    return groups;
  }
  if (groups.some((group) => Boolean(group.isLocalHost))) {
    return groups
      .map((group) => {
        if (!group.isLocalHost) return group;
        const memberIds = group.memberIds.includes(localHost.id)
          ? group.memberIds
          : [...group.memberIds, localHost.id];
        return {
          ...group,
          primary: {
            ...group.primary,
            online: Boolean(group.primary.online || localHost.online),
          },
          memberIds,
        };
      })
      .sort(
        (left, right) =>
          Number(Boolean(right.primary.online)) - Number(Boolean(left.primary.online)) ||
          left.primary.name.localeCompare(right.primary.name),
      );
  }
  return [
    ...groups,
    {
      key: localHost.id,
      primary: { ...localHost, enabled: localHost.enabled ?? true },
      members: [localHost],
      memberIds: [localHost.id],
      staleDuplicateIds: [],
      concreteHost: "loopback",
      isLocalHost: true,
    },
  ].sort(
    (left, right) =>
      Number(Boolean(right.primary.online)) - Number(Boolean(left.primary.online)) ||
      left.primary.name.localeCompare(right.primary.name),
  );
}

export function findManagedDeviceGroup(
  devices: readonly LoomManagedDevice[],
  deviceId: string,
): ManagedDeviceGroup | undefined {
  return groupManagedDevices(devices).find((group) => group.memberIds.includes(deviceId));
}

export function deduplicatePendingDevices(pending: readonly LoomManagedDevice[]): LoomManagedDevice[] {
  const sorted = pending
    .filter((device) => !device.isLocal)
    .slice()
    .sort((left, right) => (right.createdAt ?? 0) - (left.createdAt ?? 0) || left.id.localeCompare(right.id));
  const kept: Array<{ device: LoomManagedDevice; host: string | null }> = [];

  for (const device of sorted) {
    const normalizedName = normalizeManagedDeviceName(device.name);
    const host = extractConcreteDeviceHost(device.address);
    const duplicate = kept.some(
      (entry) =>
        entry.device.kind === device.kind &&
        normalizeManagedDeviceName(entry.device.name) === normalizedName &&
        !concreteHostsConflict(entry.host, host),
    );
    if (!duplicate) {
      kept.push({ device, host });
    }
  }
  return kept.map((entry) => entry.device);
}

export function selectCanonicalOtterLocaleDevices(devices: readonly LoomManagedDevice[]): LoomManagedDevice[] {
  const eligible = devices.filter(
    (device) => Boolean(device.isLocal) || (device.approval === "approved" && (device.enabled ?? true)),
  );
  return groupManagedDevices(eligible).map((group) => {
    const activeLocaleMember =
      group.members.find((member) => Boolean(member.locale?.active)) ??
      group.members.find((member) => Boolean(member.locale)) ??
      group.primary;
    return {
      ...group.primary,
      id: activeLocaleMember.id,
      locale: activeLocaleMember.locale ?? null,
    };
  });
}

export function formatManagedDeviceAddress(
  address: string,
  labels: { localOtter: string; otterSession: string },
): string {
  const trimmed = address.trim();
  const lower = trimmed.toLowerCase();
  if (lower === "otter://local") {
    return labels.localOtter;
  }
  if (lower.startsWith("otter://") || lower.startsWith("hook://")) {
    return labels.otterSession;
  }
  return trimmed;
}
