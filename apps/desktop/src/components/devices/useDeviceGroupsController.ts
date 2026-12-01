// Owns main-page device group loading, CAS-safe mutations, and group editor modal state.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { uiFormat, uiText } from "../../i18n/index.ts";
import {
  applyLocalDeviceGroupSelection,
  canonicalizeGroupMembers,
  removeProjectionGroupAndCleanRules,
  resolveCanonicalDeviceId,
  resolveCanonicalGroupChoices,
} from "../../services/deviceGroupMembership.ts";
import {
  loadProjectionSettings,
  projectionGroupNameError,
  saveProjectionSettings,
  type ProjectionGroup,
  type ProjectionSettingsView,
} from "../../services/loomApi/projectionSettings.ts";
import type { LiveProjectionPeer, ProjectionPeer } from "../../services/loomApi/projectionPeers.ts";
import { errorMessage } from "../../services/loomApi/transport.ts";
import type { ManagedDeviceGroup } from "../../services/managedDeviceGroups.ts";
import { randomId } from "../../services/randomId.ts";
import { pushAppToast, requestAppConfirmation } from "../feedback/AppFeedback";

export interface DeviceGroupDraft {
  isNew: boolean;
  group: ProjectionGroup;
}

export function useDeviceGroupsController({
  baseUrl,
  online,
  workbenchGroups,
  peers = [],
  livePeers = [],
}: {
  baseUrl: string;
  online: boolean;
  workbenchGroups: readonly ManagedDeviceGroup[];
  peers?: readonly ProjectionPeer[];
  livePeers?: readonly LiveProjectionPeer[];
}) {
  const [view, setView] = useState<ProjectionSettingsView | null>(null);
  const [busy, setBusy] = useState(false);
  const [groupDraft, setGroupDraft] = useState<DeviceGroupDraft | null>(null);
  const generation = useRef(0);
  const running = useRef(false);

  const reload = useCallback(async () => {
    if (!online || running.current) return;
    const current = generation.current;
    try {
      const next = await loadProjectionSettings(baseUrl);
      if (current === generation.current) setView(next);
    } catch {
      // Silent background sync; explicit user mutations emit top-right toasts.
    }
  }, [baseUrl, online]);

  useEffect(() => {
    const current = ++generation.current;
    running.current = false;
    setView(null);
    setBusy(false);
    setGroupDraft(null);
    if (!online) return () => void (generation.current += 1);
    void loadProjectionSettings(baseUrl)
      .then((next) => {
        if (current === generation.current) setView(next);
      })
      .catch(() => {
        // Device tree remains usable even when projection directory has not initialized yet.
      });
    return () => {
      generation.current += 1;
    };
  }, [baseUrl, online]);

  const groups = view?.settings.groups ?? [];
  const projectionDevices = view?.devices ?? [];
  const choices = useMemo(
    () => resolveCanonicalGroupChoices(workbenchGroups, projectionDevices, peers, livePeers),
    [workbenchGroups, projectionDevices, peers, livePeers],
  );

  const openCreateGroup = useCallback(() => {
    if (!online || running.current) return;
    setGroupDraft({
      isNew: true,
      group: { groupId: "group-" + randomId(), name: "", members: [] },
    });
    void reload();
  }, [online, reload]);

  const openEditGroup = useCallback(
    (group: ProjectionGroup) => {
      if (!online || running.current) return;
      setGroupDraft({
        isNew: false,
        group: {
          ...group,
          members: canonicalizeGroupMembers(group.members, workbenchGroups, projectionDevices),
        },
      });
      void reload();
    },
    [online, projectionDevices, reload, workbenchGroups],
  );

  const closeGroupDialog = useCallback(() => {
    if (!running.current) setGroupDraft(null);
  }, []);

  const saveGroupDraft = useCallback(
    async (nextGroup: ProjectionGroup) => {
      if (!online || running.current || !groupDraft) return;
      const trimmedName = nextGroup.name.trim();
      const nameError = projectionGroupNameError(trimmedName);
      if (nameError) {
        pushAppToast({ level: "error", text: nameError });
        return;
      }
      const current = generation.current;
      running.current = true;
      setBusy(true);
      try {
        const latest = await loadProjectionSettings(baseUrl);
        if (current !== generation.current) return;
        const normalized: ProjectionGroup = { ...nextGroup, name: trimmedName };
        const exists = latest.settings.groups.some((item) => item.groupId === normalized.groupId);
        if (!exists && latest.settings.groups.length >= 32) {
          pushAppToast({ level: "error", text: uiText("devices.projectionGroups.toast.limitReached") });
          return;
        }
        const nextGroups = exists
          ? latest.settings.groups.map((item) => (item.groupId === normalized.groupId ? normalized : item))
          : [...latest.settings.groups, normalized];
        const saved = await saveProjectionSettings(baseUrl, { ...latest.settings, groups: nextGroups });
        if (current !== generation.current) return;
        setView({ ...latest, settings: saved });
        setGroupDraft(null);
        pushAppToast({ level: "info", text: uiText("devices.projectionGroups.toast.saved") });
      } catch (reason) {
        if (current === generation.current) {
          pushAppToast({
            level: "error",
            text: uiFormat("devices.projectionSettings.error.unconfirmedDraftKept", { reason: errorMessage(reason) }),
          });
        }
      } finally {
        running.current = false;
        if (current === generation.current) setBusy(false);
      }
    },
    [baseUrl, groupDraft, online],
  );

  const deleteGroup = useCallback(
    async (group: ProjectionGroup) => {
      if (!online || running.current) return;
      const current = generation.current;
      const accepted = await requestAppConfirmation({
        title: uiText("devices.projectionGroups.confirmRemove.title"),
        message: uiFormat("devices.projectionGroups.confirmRemove.message", { name: group.name }),
        confirmLabel: uiText("devices.projectionGroups.confirmRemove.confirm"),
      });
      if (!accepted || current !== generation.current || running.current) return;
      running.current = true;
      setBusy(true);
      try {
        const latest = await loadProjectionSettings(baseUrl);
        if (current !== generation.current) return;
        const cleaned = removeProjectionGroupAndCleanRules(latest.settings, group.groupId);
        const saved = await saveProjectionSettings(baseUrl, cleaned);
        if (current !== generation.current) return;
        setView({ ...latest, settings: saved });
        setGroupDraft(null);
        pushAppToast({
          level: "info",
          text: uiFormat("devices.projectionGroups.toast.removed", { name: group.name }),
        });
      } catch (reason) {
        if (current === generation.current) {
          pushAppToast({
            level: "error",
            text: uiFormat("devices.projectionSettings.error.unconfirmedDraftKept", { reason: errorMessage(reason) }),
          });
        }
      } finally {
        running.current = false;
        if (current === generation.current) setBusy(false);
      }
    },
    [baseUrl, online],
  );

  const saveLocalDeviceGroups = useCallback(
    async (deviceGroup: ManagedDeviceGroup, selectedGroupIds: readonly string[]): Promise<boolean> => {
      if (!online || running.current) return false;
      const current = generation.current;
      running.current = true;
      setBusy(true);
      try {
        const latest = await loadProjectionSettings(baseUrl);
        if (current !== generation.current) return false;
        const canonicalId = resolveCanonicalDeviceId(deviceGroup, latest.devices);
        const nextGroups = applyLocalDeviceGroupSelection(
          latest.settings.groups,
          deviceGroup.memberIds,
          canonicalId,
          selectedGroupIds,
        );
        const saved = await saveProjectionSettings(baseUrl, { ...latest.settings, groups: nextGroups });
        if (current === generation.current) setView({ ...latest, settings: saved });
        return true;
      } catch (reason) {
        if (current === generation.current) {
          pushAppToast({
            level: "error",
            text: uiFormat("devices.projectionSettings.error.unconfirmedDraftKept", { reason: errorMessage(reason) }),
          });
        }
        return false;
      } finally {
        running.current = false;
        if (current === generation.current) setBusy(false);
      }
    },
    [baseUrl, online],
  );

  return {
    groups,
    projectionDevices,
    choices,
    busy,
    groupDraft,
    setGroupDraft,
    reload,
    openCreateGroup,
    openEditGroup,
    closeGroupDialog,
    saveGroupDraft,
    deleteGroup,
    saveLocalDeviceGroups,
  };
}
