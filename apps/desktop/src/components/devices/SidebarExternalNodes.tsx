// Collapsible non-local node sections in the left sidebar: Bridged LAN Hubs, Same-Account Cloud Hubs, and Friends/Temp.
import { Button } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { formatRemainingDuration } from "../../services/accountSharingModel.ts";
import type { useAccountSharingController } from "./useAccountSharingController.ts";
import type { usePeerBridgeController } from "./usePeerBridgeController.ts";

export function SidebarExternalNodes({
  online,
  collapsedIds,
  onToggleFolder,
  peerController,
  accountController,
  onOpenPeersDialog,
}: {
  online: boolean;
  collapsedIds: readonly string[];
  onToggleFolder: (folderId: string) => void;
  peerController?: ReturnType<typeof usePeerBridgeController>;
  accountController?: ReturnType<typeof useAccountSharingController>;
  onOpenPeersDialog?: (trigger: HTMLElement) => void;
}) {
  const { t, tf } = useUiText();
  const peers = peerController?.peers ?? [];
  const accountState = accountController?.state;
  const activeCloudNodes = accountState ? accountState.cloudNodes.filter((node) => node.poolEnabled) : [];

  const friendDevices = accountState
    ? accountState.friends.flatMap((friend) =>
        friend.sharedDevices.map((dev) => ({
          key: `friend:${friend.friendId}:${dev.deviceId}`,
          name: dev.name,
          online: friend.online && dev.online,
          badge: tf("devices.accountSharing.sidebar.originFriend", { name: friend.shortName }),
          isTemp: false,
        })),
      )
    : [];

  const tempDevices = accountState
    ? accountState.tempSessions.flatMap((session) =>
        session.devices.map((dev) => ({
          key: `temp:${session.sessionId}:${dev.deviceId}`,
          name: dev.name,
          online: dev.online,
          badge: tf("devices.accountSharing.sidebar.originTemp", {
            remaining: formatRemainingDuration(session.expiresAtMs),
          }),
          isTemp: true,
        })),
      )
    : [];

  const externalSharedTotal = friendDevices.length + tempDevices.length;

  return (
    <>
      {peerController ? (
        <div className="vs-bridged-section">
          <div className="vs-sidebar-head">
            <span className="vs-sidebar-head__label">
              {tf("devices.projectionPeers.sidebarCount", { count: peers.length })}
            </span>
            {onOpenPeersDialog ? (
              <Button
                compact
                variant="quiet"
                disabled={!online}
                onClick={(event) => onOpenPeersDialog(event.currentTarget)}
              >
                + {t("devices.projectionPeers.connectNodeAction")}
              </Button>
            ) : null}
          </div>

          {peers.length > 0 ? (
            <div className="vs-device-tree__groups">
              {peers.map((peer) => {
                const folderKey = `peer:${peer.peerId}`;
                const collapsed = collapsedIds.includes(folderKey);
                const live = peerController.livePeersById.get(peer.peerId);
                const isOnline = Boolean(live?.online);
                const remoteDevices = live?.devices ?? [];
                return (
                  <div key={peer.peerId} className="vs-folder-group">
                    <div className="vs-folder-row vs-folder-row--editable">
                      <Button
                        compact
                        variant="quiet"
                        className="vs-folder-row__toggle"
                        aria-expanded={!collapsed}
                        onClick={() => onToggleFolder(folderKey)}
                      >
                        <span
                          className="vs-folder-row__chevron"
                          data-collapsed={collapsed || undefined}
                          aria-hidden="true"
                        >
                          ▾
                        </span>
                        <span
                          className={`vs-status-dot${isOnline ? " vs-status-dot--online" : ""}`}
                          aria-hidden="true"
                        />
                        <span className="vs-folder-row__name" title={peer.name}>
                          {peer.name}
                        </span>
                      </Button>
                      <div className="vs-folder-row__right">
                        <span className="vs-folder-row__count">{remoteDevices.length}</span>
                        {onOpenPeersDialog ? (
                          <div className="vs-folder-row__actions">
                            <Button
                              compact
                              variant="quiet"
                              aria-label={tf("devices.projectionPeers.managePeerAriaLabel", { name: peer.name })}
                              onClick={(event) => onOpenPeersDialog(event.currentTarget)}
                            >
                              {t("devices.projectionPeers.manageShortAction")}
                            </Button>
                          </div>
                        ) : null}
                      </div>
                    </div>
                    <div className="vs-folder-group__body" hidden={collapsed}>
                      {remoteDevices.length > 0 ? (
                        remoteDevices.map((dev) => (
                          <div key={dev.deviceId} className="vs-remote-member-row" title={dev.name}>
                            <span className="vs-remote-member-row__left">
                              <span className="vs-status-dot vs-status-dot--online" aria-hidden="true" />
                              <span className="vs-remote-member-row__name">{dev.name}</span>
                            </span>
                          </div>
                        ))
                      ) : (
                        <span className="vs-folder-muted-hint">
                          {isOnline
                            ? t("devices.projectionPeers.noOnlineRemoteDevices")
                            : t("devices.projectionPeers.statusWaitingOrOffline")}
                        </span>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          ) : null}
        </div>
      ) : null}

      {accountController ? (
        <div className="vs-bridged-section">
          <div className="vs-sidebar-head">
            <span className="vs-sidebar-head__label">
              {tf("devices.accountSharing.sidebar.sameAccountCount", { count: activeCloudNodes.length })}
            </span>
          </div>

          {activeCloudNodes.length > 0 ? (
            <div className="vs-device-tree__groups">
              {activeCloudNodes.map((node) => {
                const folderKey = `acct:${node.nodeId}`;
                const collapsed = collapsedIds.includes(folderKey);
                return (
                  <div key={node.nodeId} className="vs-folder-group">
                    <div className="vs-folder-row">
                      <Button
                        compact
                        variant="quiet"
                        className="vs-folder-row__toggle"
                        aria-expanded={!collapsed}
                        onClick={() => onToggleFolder(folderKey)}
                      >
                        <span
                          className="vs-folder-row__chevron"
                          data-collapsed={collapsed || undefined}
                          aria-hidden="true"
                        >
                          ▾
                        </span>
                        <span
                          className={`vs-status-dot${node.online ? " vs-status-dot--online" : ""}`}
                          aria-hidden="true"
                        />
                        <span className="vs-folder-row__name" title={node.name}>
                          {node.name}
                        </span>
                      </Button>
                      <span className="vs-folder-row__count">{node.devices.length}</span>
                    </div>
                    <div className="vs-folder-group__body" hidden={collapsed}>
                      {node.devices.map((dev) => (
                        <div key={dev.deviceId} className="vs-remote-member-row" title={dev.name}>
                          <span className="vs-remote-member-row__left">
                            <span
                              className={`vs-status-dot${dev.online ? " vs-status-dot--online" : ""}`}
                              aria-hidden="true"
                            />
                            <span className="vs-remote-member-row__name">{dev.name}</span>
                          </span>
                          <span className="vs-member-origin vs-member-origin--account">
                            {t("devices.accountSharing.sidebar.originSameAccount")}
                          </span>
                        </div>
                      ))}
                    </div>
                  </div>
                );
              })}
            </div>
          ) : null}
        </div>
      ) : null}

      {accountController ? (
        <div className="vs-bridged-section">
          <div className="vs-sidebar-head">
            <span className="vs-sidebar-head__label">
              {tf("devices.accountSharing.sidebar.friendsAndTempCount", { count: externalSharedTotal })}
            </span>
          </div>

          {externalSharedTotal > 0 ? (
            <div className="vs-device-tree__groups">
              {[...friendDevices, ...tempDevices].map((item) => (
                <div key={item.key} className="vs-remote-member-row" title={item.name}>
                  <span className="vs-remote-member-row__left">
                    <span
                      className={`vs-status-dot${
                        item.isTemp
                          ? " vs-status-dot--temp"
                          : item.online
                            ? " vs-status-dot--online"
                            : ""
                      }`}
                      aria-hidden="true"
                    />
                    <span className="vs-remote-member-row__name">{item.name}</span>
                  </span>
                  <span
                    className={`vs-member-origin ${
                      item.isTemp ? "vs-member-origin--temp" : "vs-member-origin--friend"
                    }`}
                    title={item.badge}
                  >
                    {item.badge}
                  </span>
                </div>
              ))}
            </div>
          ) : null}
        </div>
      ) : null}
    </>
  );
}
