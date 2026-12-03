// Owns polling, pairing requests, approval/rejection, and removal of bridged peer Loom hubs.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { uiFormat, uiText } from "../../i18n/index.ts";
import { startDisplayPolling } from "../../services/displayPolling.ts";
import {
  connectProjectionPeer,
  decidePendingProjectionPeers,
  loadProjectionPeerBridge,
  removeProjectionPeer,
  type LiveProjectionPeer,
  type ProjectionPeer,
  type ProjectionPeerBridgeView,
} from "../../services/loomApi/projectionPeers.ts";
import { errorMessage } from "../../services/loomApi/transport.ts";
import { pushAppToast, requestAppConfirmation } from "../feedback/AppFeedback";

export function usePeerBridgeController({ baseUrl, online }: { baseUrl: string; online: boolean }) {
  const [bridge, setBridge] = useState<ProjectionPeerBridgeView | null>(null);
  const [busy, setBusy] = useState(false);
  const [selectedPendingPeerIds, setSelectedPendingPeerIds] = useState<string[]>([]);
  const generation = useRef(0);
  const polling = useRef<number | null>(null);
  const mutating = useRef(false);

  const refresh = useCallback(
    async (quiet = true) => {
      const version = generation.current;
      if (!online || mutating.current || polling.current === version) return;
      polling.current = version;
      if (!quiet) setBusy(true);
      try {
        const next = await loadProjectionPeerBridge(baseUrl);
        if (version === generation.current) setBridge(next);
      } catch (reason) {
        if (!quiet && version === generation.current) {
          pushAppToast({ level: "error", text: errorMessage(reason) });
        }
      } finally {
        if (polling.current === version) polling.current = null;
        if (!quiet && version === generation.current) setBusy(false);
      }
    },
    [baseUrl, online],
  );

  useEffect(() => {
    generation.current += 1;
    polling.current = null;
    mutating.current = false;
    setBridge(null);
    setBusy(false);
    setSelectedPendingPeerIds([]);
    if (!online) return () => void (generation.current += 1);
    const load = () => void refresh(true);
    const stop = startDisplayPolling(load, 5000, load);
    return () => {
      generation.current += 1;
      stop();
    };
  }, [baseUrl, online, refresh]);

  const connectPeer = useCallback(
    async (target: string): Promise<boolean> => {
      const trimmed = target.trim();
      if (!online || mutating.current || !trimmed) return false;
      const version = generation.current;
      mutating.current = true;
      setBusy(true);
      try {
        const next = await connectProjectionPeer(baseUrl, trimmed);
        if (version === generation.current) {
          setBridge(next);
          pushAppToast({ level: "info", text: uiText("devices.projectionPeers.toast.connectSent") });
        }
        return true;
      } catch (reason) {
        if (version === generation.current) {
          const raw = errorMessage(reason);
          const friendly = raw.includes("peer_local_lan_disabled")
            ? uiText("devices.projectionPeers.error.enableLocalLanFirst")
            : raw.includes("peer_invalid_invite_code")
              ? uiText("devices.projectionPeers.error.invalidInviteCode")
              : uiFormat("devices.projectionPeers.error.withRetryHint", { reason: raw });
          pushAppToast({ level: "error", text: friendly });
        }
        return false;
      } finally {
        mutating.current = false;
        if (version === generation.current) setBusy(false);
      }
    },
    [baseUrl, online],
  );

  const decidePeers = useCallback(
    async (approveIds: readonly string[], rejectIds: readonly string[]): Promise<boolean> => {
      if (!online || mutating.current || (approveIds.length === 0 && rejectIds.length === 0)) return true;
      const version = generation.current;
      mutating.current = true;
      setBusy(true);
      try {
        const next = await decidePendingProjectionPeers(baseUrl, approveIds, rejectIds);
        if (version === generation.current) {
          setBridge(next);
          setSelectedPendingPeerIds([]);
        }
        return true;
      } catch (reason) {
        if (version === generation.current) {
          pushAppToast({ level: "error", text: errorMessage(reason) });
        }
        return false;
      } finally {
        mutating.current = false;
        if (version === generation.current) setBusy(false);
      }
    },
    [baseUrl, online],
  );

  const removePeerDirect = useCallback(
    async (peer: ProjectionPeer): Promise<boolean> => {
      if (!online || mutating.current) return false;
      const version = generation.current;
      mutating.current = true;
      setBusy(true);
      try {
        const latest = await loadProjectionPeerBridge(baseUrl);
        if (version !== generation.current) return false;
        const nextState = await removeProjectionPeer(baseUrl, latest.state.revision, peer.peerId);
        if (version === generation.current) {
          setBridge({
            ...latest,
            state: nextState,
            livePeers: latest.livePeers.filter((item) => item.peerId !== peer.peerId),
          });
          pushAppToast({ level: "info", text: uiText("devices.projectionPeers.notice.removed") });
        }
        return true;
      } catch (reason) {
        if (version === generation.current) {
          pushAppToast({ level: "error", text: errorMessage(reason) });
        }
        return false;
      } finally {
        mutating.current = false;
        if (version === generation.current) setBusy(false);
      }
    },
    [baseUrl, online],
  );

  const peers = bridge?.state.peers ?? [];
  const pendingPeers = bridge?.pending ?? [];
  const livePeers = bridge?.livePeers ?? [];
  const livePeersById = useMemo(() => {
    const map = new Map<string, LiveProjectionPeer>();
    for (const item of livePeers) map.set(item.peerId, item);
    return map;
  }, [livePeers]);

  return {
    bridge,
    peers,
    pendingPeers,
    livePeers,
    livePeersById,
    busy,
    selectedPendingPeerIds,
    setSelectedPendingPeerIds,
    refresh,
    connectPeer,
    decidePeers,
    removePeerDirect,
  };
}
