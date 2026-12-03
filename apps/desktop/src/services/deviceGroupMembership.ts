// Pure membership, deduplication, and cross-node folder-tree partitioning helpers for main-page device groups.
import { uiFormat } from "../i18n/index.ts";
import type { LiveProjectionPeer, ProjectionPeer } from "./loomApi/projectionPeers.ts";
import {
  projectionDeviceKey,
  type ProjectionDeviceChoice,
  type ProjectionDeviceRef,
  type ProjectionGroup,
  type ProjectionSettings,
} from "./loomApi/projectionSettings.ts";
import type { ManagedDeviceGroup } from "./managedDeviceGroups.ts";

export interface RemoteGroupMemberView {
  key: string;
  peerId?: string;
  name: string;
  hubName: string | null;
  title: string;
}

export interface PartitionedGroupFolder<T> {
  group: ProjectionGroup;
  localEntries: T[];
  remoteMembers: RemoteGroupMemberView[];
  totalCount: number;
}

export interface HubCandidateSection {
  hubKey: string;
  hubName: string;
  isLocal: boolean;
  choices: ProjectionDeviceChoice[];
}

export function resolveCanonicalDeviceId(
  group: ManagedDeviceGroup,
  projectionDevices: readonly ProjectionDeviceChoice[],
): string {
  const keyed = projectionDevices.find((item) => !item.peerId && group.memberIds.includes(item.deviceId));
  return keyed ? keyed.deviceId : group.primary.id;
}

export function resolveCanonicalGroupChoices(
  workbenchGroups: readonly ManagedDeviceGroup[],
  projectionDevices: readonly ProjectionDeviceChoice[],
  peers: readonly ProjectionPeer[] = [],
  livePeers: readonly LiveProjectionPeer[] = [],
): ProjectionDeviceChoice[] {
  const choices: ProjectionDeviceChoice[] = [];
  const seenKeys = new Set<string>();
  const coveredLocalIds = new Set<string>();

  for (const group of workbenchGroups) {
    for (const id of group.memberIds) coveredLocalIds.add(id);
    coveredLocalIds.add(group.primary.id);
    const choice: ProjectionDeviceChoice = {
      deviceId: resolveCanonicalDeviceId(group, projectionDevices),
      name: group.primary.name,
    };
    seenKeys.add(projectionDeviceKey(choice));
    choices.push(choice);
  }

  for (const device of projectionDevices) {
    const key = projectionDeviceKey(device);
    if (!device.peerId) {
      if (!coveredLocalIds.has(device.deviceId) && !seenKeys.has(key)) {
        coveredLocalIds.add(device.deviceId);
        seenKeys.add(key);
        choices.push(device);
      }
    } else if (!seenKeys.has(key)) {
      seenKeys.add(key);
      choices.push(device);
    }
  }

  const peerNameById = new Map(peers.map((p) => [p.peerId, p.name]));
  for (const live of livePeers) {
    const peerName = peerNameById.get(live.peerId) ?? live.peerId;
    for (const dev of live.devices) {
      const choice: ProjectionDeviceChoice = {
        peerId: live.peerId,
        deviceId: dev.deviceId,
        name: `${peerName} / ${dev.name}`,
      };
      const key = projectionDeviceKey(choice);
      if (!seenKeys.has(key)) {
        seenKeys.add(key);
        choices.push(choice);
      }
    }
  }
  return choices;
}

export function groupChoicesByHub(
  choices: readonly ProjectionDeviceChoice[],
  localHubLabel: string,
  peers: readonly ProjectionPeer[] = [],
): HubCandidateSection[] {
  const peerNameById = new Map(peers.map((p) => [p.peerId, p.name]));
  const localChoices: ProjectionDeviceChoice[] = [];
  const byPeer = new Map<string, ProjectionDeviceChoice[]>();

  for (const choice of choices) {
    if (!choice.peerId) {
      localChoices.push(choice);
      continue;
    }
    const list = byPeer.get(choice.peerId) ?? [];
    const sepIndex = choice.name.indexOf(" / ");
    const cleanDeviceName = sepIndex >= 0 ? choice.name.slice(sepIndex + 3) : choice.name;
    list.push({ ...choice, name: cleanDeviceName });
    byPeer.set(choice.peerId, list);
  }

  const sections: HubCandidateSection[] = [];
  if (localChoices.length > 0) {
    sections.push({ hubKey: "__local__", hubName: localHubLabel, isLocal: true, choices: localChoices });
  }
  for (const [peerId, peerChoices] of byPeer) {
    const firstOriginal = choices.find((c) => c.peerId === peerId)?.name ?? "";
    const sepIdx = firstOriginal.indexOf(" / ");
    const fallbackPeerName = sepIdx >= 0 ? firstOriginal.slice(0, sepIdx) : peerId.slice(0, 12);
    sections.push({
      hubKey: peerId,
      hubName: peerNameById.get(peerId) ?? fallbackPeerName,
      isLocal: false,
      choices: peerChoices,
    });
  }
  return sections;
}

export function canonicalizeGroupMembers(
  members: readonly ProjectionDeviceRef[],
  workbenchGroups: readonly ManagedDeviceGroup[],
  projectionDevices: readonly ProjectionDeviceChoice[],
): ProjectionDeviceRef[] {
  const deduped = new Map<string, ProjectionDeviceRef>();
  for (const member of members) {
    if (!member.peerId) {
      const matched = workbenchGroups.find(
        (group) => group.memberIds.includes(member.deviceId) || group.primary.id === member.deviceId,
      );
      if (matched) {
        const ref: ProjectionDeviceRef = { deviceId: resolveCanonicalDeviceId(matched, projectionDevices) };
        deduped.set(projectionDeviceKey(ref), ref);
        continue;
      }
    }
    deduped.set(projectionDeviceKey(member), member);
  }
  return [...deduped.values()];
}

export function selectedGroupIdsForLocalDevice(
  groups: readonly ProjectionGroup[],
  memberIds: readonly string[],
): string[] {
  const idSet = new Set(memberIds);
  return groups
    .filter((group) => group.members.some((member) => !member.peerId && idSet.has(member.deviceId)))
    .map((group) => group.groupId);
}

export function applyLocalDeviceGroupSelection(
  groups: readonly ProjectionGroup[],
  memberIds: readonly string[],
  canonicalDeviceId: string,
  selectedGroupIds: readonly string[],
): ProjectionGroup[] {
  const idSet = new Set([...memberIds, canonicalDeviceId]);
  const selectedSet = new Set(selectedGroupIds);

  return groups.map((group) => {
    const shouldInclude = selectedSet.has(group.groupId);
    const hasLocalMatch = group.members.some((member) => !member.peerId && idSet.has(member.deviceId));
    if (!shouldInclude) {
      if (!hasLocalMatch) return group;
      return {
        ...group,
        members: group.members.filter((member) => Boolean(member.peerId) || !idSet.has(member.deviceId)),
      };
    }
    const cleaned = group.members.filter(
      (member) => Boolean(member.peerId) || !idSet.has(member.deviceId) || member.deviceId === canonicalDeviceId,
    );
    const alreadyCanonical = cleaned.some((member) => !member.peerId && member.deviceId === canonicalDeviceId);
    if (alreadyCanonical || cleaned.length >= 64) {
      return { ...group, members: cleaned };
    }
    return { ...group, members: [...cleaned, { deviceId: canonicalDeviceId }] };
  });
}

export function partitionDevicesByGroup<T extends { group: ManagedDeviceGroup }>(
  deviceEntries: readonly T[],
  groups: readonly ProjectionGroup[],
  projectionDevices: readonly ProjectionDeviceChoice[],
  peers: readonly ProjectionPeer[] = [],
): {
  folders: PartitionedGroupFolder<T>[];
  ungroupedEntries: T[];
} {
  const directoryByKey = new Map(projectionDevices.map((item) => [projectionDeviceKey(item), item.name]));
  const peerNameById = new Map(peers.map((p) => [p.peerId, p.name]));
  const assignedGroupKeys = new Set<string>();

  const folders: PartitionedGroupFolder<T>[] = groups.map((group) => {
    const localMemberIds = new Set(group.members.filter((m) => !m.peerId).map((m) => m.deviceId));
    const matchedLocalIds = new Set<string>();
    const localEntries: T[] = [];

    for (const entry of deviceEntries) {
      const candidateIds = [entry.group.primary.id, ...entry.group.memberIds];
      const matched = candidateIds.filter((id) => localMemberIds.has(id));
      if (matched.length > 0) {
        localEntries.push(entry);
        assignedGroupKeys.add(entry.group.key);
        for (const id of matched) matchedLocalIds.add(id);
      }
    }

    const remoteMembers: RemoteGroupMemberView[] = [];
    for (const member of group.members) {
      if (!member.peerId && matchedLocalIds.has(member.deviceId)) continue;
      const key = projectionDeviceKey(member);
      const rawName = directoryByKey.get(key);
      let name = rawName ?? uiFormat("devices.projection.unavailableDevice", { id: member.deviceId });
      let hubName: string | null = member.peerId ? peerNameById.get(member.peerId) ?? null : null;
      if (member.peerId && rawName) {
        const sepIdx = rawName.indexOf(" / ");
        if (sepIdx >= 0) {
          hubName = hubName ?? rawName.slice(0, sepIdx);
          name = rawName.slice(sepIdx + 3);
        }
      }
      const title = member.peerId ? `${hubName ?? member.peerId} / ${name}` : member.deviceId;
      remoteMembers.push({ key, peerId: member.peerId, name, hubName, title });
    }

    return {
      group,
      localEntries,
      remoteMembers,
      totalCount: localEntries.length + remoteMembers.length,
    };
  });

  const ungroupedEntries = deviceEntries.filter((entry) => !assignedGroupKeys.has(entry.group.key));
  return { folders, ungroupedEntries };
}

export function removeProjectionGroupAndCleanRules(settings: ProjectionSettings, groupId: string): ProjectionSettings {
  const nextGroups = settings.groups.filter((item) => item.groupId !== groupId);
  const validIds = new Set(nextGroups.map((item) => item.groupId));
  return {
    ...settings,
    groups: nextGroups,
    rules: settings.rules.map((rule) => ({
      ...rule,
      blacklistGroups: rule.blacklistGroups.filter((id) => validIds.has(id)),
      whitelist: {
        ...rule.whitelist,
        groups: rule.whitelist.groups.filter((id) => validIds.has(id)),
      },
    })),
  };
}
