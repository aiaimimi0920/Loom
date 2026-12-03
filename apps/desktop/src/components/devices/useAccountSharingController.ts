// Controller hook managing Cloud Access UI state, real daemon account status sync, and modal actions.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { uiFormat, uiText } from "../../i18n/index.ts";
import { accountRequest } from "../../services/accountLogin.ts";
import {
  addFriendByHandle,
  connectTemporarySession,
  decideFriendRequests,
  endTemporarySession,
  issueTemporaryGrant,
  loadAccountSharingState,
  projectAccountSharingPeers,
  removeFriend,
  revokeTemporaryGrant,
  saveAccountSharingState,
  syncDaemonAccountView,
  toggleCloudNodePool,
  updateFriendPermission,
  type AccountSharingState,
  type AccountSharingTab,
} from "../../services/accountSharingModel.ts";
import type { ManagedDeviceGroup } from "../../services/managedDeviceGroups.ts";
import { pushAppToast } from "../feedback/AppFeedback.tsx";

export interface OwnExposableDeviceOption {
  value: string;
  label: string;
  searchText: string;
}

export function useAccountSharingController({
  baseUrl,
  online,
  workbenchGroups,
}: {
  baseUrl: string;
  online: boolean;
  workbenchGroups: readonly ManagedDeviceGroup[];
}) {
  const [state, setState] = useState<AccountSharingState>(() => loadAccountSharingState());
  const [dialogOpen, setDialogOpen] = useState(false);
  const [activeTab, setActiveTab] = useState<AccountSharingTab>("account");
  const [selectedPendingFriendIds, setSelectedPendingFriendIds] = useState<string[]>([]);
  const generation = useRef(0);

  const commit = useCallback((updater: (prev: AccountSharingState) => AccountSharingState) => {
    setState((prev) => {
      const next = updater(prev);
      saveAccountSharingState(next);
      return next;
    });
  }, []);

  useEffect(() => {
    const token = ++generation.current;
    setDialogOpen(false);
    if (!online) return () => void (generation.current += 1);
    void accountRequest(baseUrl, "status")
      .then((view) => {
        if (token !== generation.current) return;
        commit((prev) => syncDaemonAccountView(prev, view));
      })
      .catch(() => {
        // Unsigned or offline local hub keeps local Cloud Access state intact.
      });
    return () => {
      generation.current += 1;
    };
  }, [baseUrl, commit, online]);

  const ownDeviceOptions = useMemo<OwnExposableDeviceOption[]>(() => {
    const list: OwnExposableDeviceOption[] = [];
    const seen = new Set<string>();
    for (const group of workbenchGroups) {
      const id = group.primary.id;
      if (!seen.has(id)) {
        seen.add(id);
        list.push({ value: id, label: group.primary.name, searchText: group.primary.name });
      }
    }
    for (const node of state.cloudNodes) {
      if (!node.poolEnabled) continue;
      for (const dev of node.devices) {
        if (!seen.has(dev.deviceId)) {
          seen.add(dev.deviceId);
          list.push({
            value: dev.deviceId,
            label: dev.name,
            searchText: `${node.name} ${dev.name}`,
          });
        }
      }
    }
    return list;
  }, [state.cloudNodes, workbenchGroups]);

  const projection = useMemo(() => projectAccountSharingPeers(state), [state]);

  const openDialog = useCallback((tab?: AccountSharingTab) => {
    if (tab) setActiveTab(tab);
    setDialogOpen(true);
  }, []);

  const handleToggleCloudPool = useCallback(
    (nodeId: string, enabled: boolean) => {
      commit((prev) => toggleCloudNodePool(prev, nodeId, enabled));
    },
    [commit],
  );

  const handleAddFriend = useCallback(
    (rawHandle: string): boolean => {
      const defaultExposed = ownDeviceOptions[0] ? [ownDeviceOptions[0].value] : [];
      let ok = false;
      commit((prev) => {
        const result = addFriendByHandle(prev, rawHandle, defaultExposed);
        if (result.status === "exists") {
          pushAppToast({
            level: "warning",
            text: uiFormat("devices.accountSharing.toast.friendExists", { handle: result.handle }),
          });
          return prev;
        }
        if (result.status !== "added") return prev;
        ok = true;
        pushAppToast({
          level: "info",
          text: uiFormat("devices.accountSharing.toast.friendAdded", { handle: result.handle }),
        });
        return result.state;
      });
      return ok;
    },
    [commit, ownDeviceOptions],
  );

  const handleUpdateFriend = useCallback(
    (friendId: string, patch: { allowPush?: boolean; exposedDeviceIds?: string[] }) => {
      commit((prev) => updateFriendPermission(prev, friendId, patch));
    },
    [commit],
  );

  const handleRemoveFriend = useCallback(
    (friendId: string, displayName: string) => {
      commit((prev) => removeFriend(prev, friendId));
      pushAppToast({
        level: "info",
        text: uiFormat("devices.accountSharing.toast.friendRemoved", { name: displayName }),
      });
    },
    [commit],
  );

  const handleDecidePendingFriends = useCallback(
    (approveIds: readonly string[], rejectIds: readonly string[]) => {
      if (approveIds.length === 0 && rejectIds.length === 0) return;
      commit((prev) => decideFriendRequests(prev, approveIds, rejectIds));
      setSelectedPendingFriendIds([]);
      if (approveIds.length > 0) {
        pushAppToast({
          level: "info",
          text: uiFormat("devices.accountSharing.toast.friendsApproved", { count: approveIds.length }),
        });
      }
    },
    [commit],
  );

  const handleIssueGrant = useCallback(
    (exposedDeviceIds: readonly string[], ttlMinutes: number) => {
      if (exposedDeviceIds.length === 0) {
        pushAppToast({
          level: "warning",
          text: uiText("devices.accountSharing.toast.selectExposeDeviceFirst"),
        });
        return;
      }
      commit((prev) => {
        const { state: next, grant } = issueTemporaryGrant(prev, exposedDeviceIds, ttlMinutes);
        pushAppToast({
          level: "info",
          text: uiFormat("devices.accountSharing.toast.codeGenerated", { code: grant.code }),
        });
        return next;
      });
    },
    [commit],
  );

  const handleRevokeGrant = useCallback(
    (grantId: string, code: string) => {
      commit((prev) => revokeTemporaryGrant(prev, grantId));
      pushAppToast({
        level: "info",
        text: uiFormat("devices.accountSharing.toast.codeRevoked", { code }),
      });
    },
    [commit],
  );

  const handleConnectTempSession = useCallback(
    (rawHandle: string, rawCode: string): boolean => {
      let connected = false;
      commit((prev) => {
        const result = connectTemporarySession(prev, rawHandle, rawCode);
        if (!result.session) {
          pushAppToast({ level: "error", text: uiText("devices.accountSharing.toast.tempInvalidInput") });
          return prev;
        }
        connected = true;
        pushAppToast({
          level: "info",
          text: uiFormat("devices.accountSharing.toast.tempConnected", { handle: result.session.handle }),
        });
        return result.state;
      });
      return connected;
    },
    [commit],
  );

  const handleEndTempSession = useCallback(
    (sessionId: string, handle: string) => {
      commit((prev) => endTemporarySession(prev, sessionId));
      pushAppToast({
        level: "info",
        text: uiFormat("devices.accountSharing.toast.tempEnded", { handle }),
      });
    },
    [commit],
  );

  return {
    state,
    dialogOpen,
    setDialogOpen,
    activeTab,
    setActiveTab,
    openDialog,
    ownDeviceOptions,
    projection,
    pendingFriends: state.pendingFriends,
    selectedPendingFriendIds,
    setSelectedPendingFriendIds,
    handleToggleCloudPool,
    handleAddFriend,
    handleUpdateFriend,
    handleRemoveFriend,
    handleDecidePendingFriends,
    handleIssueGrant,
    handleRevokeGrant,
    handleConnectTempSession,
    handleEndTempSession,
  };
}
