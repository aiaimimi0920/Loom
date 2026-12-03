// Streamlined IP:Port / invite-code Peer Hub connection modal without manual cryptographic forms.
import { useState } from "react";
import { Button, EmptyState, IconButton, Input } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { formatLanEndpointLabel } from "../../services/loomApi/otterConnections.ts";
import { encodePeerInviteCode, type ProjectionPeer } from "../../services/loomApi/projectionPeers.ts";
import { ShellIcon } from "../app/appShell";
import { pushAppToast, requestAppConfirmation } from "../feedback/AppFeedback";
import type { usePeerBridgeController } from "./usePeerBridgeController";
import "./ProjectionPeersPanel.css";

export function ProjectionPeersPanel({
  online,
  peerController,
  onOpenAccessPolicy,
}: {
  baseUrl?: string;
  online: boolean;
  peerController: ReturnType<typeof usePeerBridgeController>;
  onOpenAccessPolicy?: () => void;
}) {
  const { t, tf } = useUiText();
  const trustWarning = t("devices.projectionPeers.trustWarning");
  const [target, setTarget] = useState("");
  const { bridge, peers, livePeersById, busy } = peerController;
  const disabled = busy || !online;

  const localOrigin = bridge?.state.localConnection?.origin ?? null;
  const inviteCode = bridge ? encodePeerInviteCode(bridge.state, bridge.localName) : null;

  const copyInviteCode = async () => {
    if (!inviteCode) return;
    try {
      await navigator.clipboard.writeText(inviteCode);
      pushAppToast({ level: "info", text: t("devices.projectionPeers.toast.codeCopied") });
    } catch {
      pushAppToast({ level: "error", text: t("common.copyFailed") });
    }
  };

  const handleConnect = async () => {
    const ok = await peerController.connectPeer(target);
    if (ok) setTarget("");
  };

  const handleDisconnect = async (peer: ProjectionPeer) => {
    const accepted = await requestAppConfirmation({
      title: t("devices.projectionPeers.confirmRemove.title"),
      message: trustWarning,
      confirmLabel: t("devices.projectionPeers.confirmRemove.confirm"),
    });
    if (!accepted) return;
    await peerController.removePeerDirect(peer);
  };

  return (
    <section
      className="projection-peers-dialog"
      aria-label={t("devices.projectionPeers.ariaLabel")}
      aria-busy={busy || undefined}
    >
      <IconButton
        className="projection-peers__refresh-icon"
        variant="quiet"
        compact
        loading={busy}
        disabled={disabled}
        label={t("devices.projectionPeers.refreshAction")}
        onClick={() => void peerController.refresh(false)}
      >
        <ShellIcon kind="refresh" />
      </IconButton>

      <div className="projection-peers-self-bar">
        {localOrigin ? (
          <>
            <span className="projection-peers-self-bar__text">
              {t("devices.projectionPeers.selfNodePrefix")}
              <code>{formatLanEndpointLabel(localOrigin)}</code>
            </span>
            <Button compact variant="quiet" disabled={!inviteCode} onClick={() => void copyInviteCode()}>
              {t("devices.projectionPeers.copyInviteCode")}
            </Button>
          </>
        ) : (
          <>
            <span className="projection-peers-self-bar__muted">
              {t("devices.projectionPeers.lanListenerOffHint")}
            </span>
            {onOpenAccessPolicy ? (
              <Button compact variant="secondary" onClick={onOpenAccessPolicy}>
                {t("devices.projectionPeers.enableLanAction")}
              </Button>
            ) : null}
          </>
        )}
      </div>

      <form
        className="projection-peers-connect-row"
        onSubmit={(event) => {
          event.preventDefault();
          void handleConnect();
        }}
      >
        <Input
          aria-label={t("devices.projectionPeers.targetPlaceholder")}
          placeholder={t("devices.projectionPeers.targetPlaceholder")}
          maxLength={12288}
          disabled={disabled}
          value={target}
          onChange={(event) => setTarget(event.target.value)}
        />
        <Button compact type="submit" variant="primary" loading={busy} disabled={disabled || !target.trim()}>
          {t("devices.projectionPeers.connectAction")}
        </Button>
      </form>

      <div className="projection-peer-section">
        {peers.length === 0 ? (
          <EmptyState title={t("devices.projectionPeers.empty")} compact />
        ) : (
          <div className="projection-peer-list">
            {peers.map((peer) => {
              const live = livePeersById.get(peer.peerId);
              const isOnline = Boolean(live?.online);
              const deviceCount = live?.devices.length ?? 0;
              return (
                <div className="projection-peer-card" key={peer.peerId}>
                  <div className="projection-peer__identity">
                    <span className="projection-peer__title">
                      <span
                        className={`vs-status-dot${isOnline ? " vs-status-dot--online" : ""}`}
                        aria-hidden="true"
                      />
                      <strong>{peer.name}</strong>
                      <span className={`projection-peer__state${isOnline ? " projection-peer__state--online" : ""}`}>
                        {isOnline
                          ? tf("devices.projectionPeers.statusBridged", { count: deviceCount })
                          : t("devices.projectionPeers.statusWaitingOrOffline")}
                      </span>
                    </span>
                    <code>{formatLanEndpointLabel(peer.origin)}</code>
                  </div>
                  <div className="projection-peer__actions">
                    <Button
                      compact
                      variant="quiet"
                      aria-label={tf("devices.projectionPeers.removePeerAriaLabel", { name: peer.name })}
                      disabled={disabled}
                      onClick={() => void handleDisconnect(peer)}
                    >
                      {t("devices.projectionPeers.disconnectAction")}
                    </Button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}
