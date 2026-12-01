// Left-rail Mode A ([Node Topology | Device Groups]) sidebar inside the unified Devices & Virtual Screens workbench.
import { Button, EmptyState, Notice, SegmentedControl } from "@neuro/ui";
import { useId, useMemo, useRef, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import { virtualHubTierFromPeerId } from "../../services/accountSharingModel.ts";
import { partitionDevicesByGroup } from "../../services/deviceGroupMembership.ts";
import type { WallEndpoint, WallEndpointStatus, WallLayout } from "../../services/loomApi/wallTypes.ts";
import type { ManagedDeviceGroup } from "../../services/managedDeviceGroups.ts";
import { computePhysicalScreenClaims } from "../../services/virtualScreenGeometry.ts";
import { DeviceGroupDialog } from "./DeviceGroupDialog";
import "./DeviceGroupTree.css";
import { ManagedDeviceDialogs } from "./ManagedDeviceDialogs";
import { SidebarExternalNodes } from "./SidebarExternalNodes.tsx";
import type { useAccountSharingController } from "./useAccountSharingController.ts";
import type { useDeviceGroupsController } from "./useDeviceGroupsController";
import { deviceKindLabels, useManagedDevicesController } from "./useManagedDevicesController";
import type { usePeerBridgeController } from "./usePeerBridgeController";

export { deviceKindLabels };

type SidebarViewMode = "nodes" | "groups";

export function ManagedDevicesPanel({
  controller,
  groupController,
  peerController,
  accountController,
  online = true,
  endpoints = [],
  allLayouts = [],
  busy = false,
  onAddEndpoint,
  onIdentifyEndpoint,
  onOpenPeersDialog,
}: {
  controller: ReturnType<typeof useManagedDevicesController>;
  groupController?: ReturnType<typeof useDeviceGroupsController>;
  peerController?: ReturnType<typeof usePeerBridgeController>;
  accountController?: ReturnType<typeof useAccountSharingController>;
  online?: boolean;
  endpoints?: readonly WallEndpointStatus[];
  allLayouts?: readonly WallLayout[];
  busy?: boolean;
  onAddEndpoint?: (endpoint: WallEndpoint) => void;
  onIdentifyEndpoint?: (endpointId: string) => void;
  onOpenPeersDialog?: (trigger: HTMLElement) => void;
}) {
  const { t, tf } = useUiText();
  const modeFieldName = useId();
  const { loading, editingDevice, setEditingDevice } = controller;
  const groups = controller.workbenchGroups ?? controller.deviceGroups;
  const containerRef = useRef<HTMLDivElement>(null);
  const addGroupBtnRef = useRef<HTMLButtonElement>(null);
  const groupReturnRef = useRef<HTMLElement | null>(null);

  const [viewMode, setViewMode] = useState<SidebarViewMode>("nodes");
  const [collapsedIds, setCollapsedIds] = useState<string[]>([]);

  const matchedEndpointIds = new Set<string>();
  const deviceEntries = groups.map((group) => {
    const memberSet = new Set(group.memberIds);
    const byOutput = new Map<string, WallEndpointStatus>();
    for (const entry of endpoints) {
      if (memberSet.has(entry.endpoint.deviceId) || entry.endpoint.deviceId === group.primary.id) {
        matchedEndpointIds.add(entry.endpoint.endpointId);
        const existing = byOutput.get(entry.endpoint.outputId);
        if (!existing) {
          byOutput.set(entry.endpoint.outputId, entry);
          continue;
        }
        const entryRank = Number(entry.online) * 2 + Number(entry.endpoint.deviceId !== "device-000-local");
        const existingRank = Number(existing.online) * 2 + Number(existing.endpoint.deviceId !== "device-000-local");
        if (entryRank > existingRank) {
          byOutput.set(entry.endpoint.outputId, entry);
        }
      }
    }
    return { group, attached: [...byOutput.values()] };
  });

  const orphanEndpoints = endpoints.filter((entry) => !matchedEndpointIds.has(entry.endpoint.endpointId));
  const projectionGroups = groupController?.groups ?? [];
  const mergedPeers = useMemo(
    () => [...(peerController?.peers ?? []), ...(accountController?.projection.peers ?? [])],
    [peerController?.peers, accountController?.projection.peers],
  );
  const partitioned = partitionDevicesByGroup(
    deviceEntries,
    projectionGroups,
    groupController?.choices ?? [],
    mergedPeers,
  );

  const toggleFolder = (folderId: string) => {
    setCollapsedIds((prev) =>
      prev.includes(folderId) ? prev.filter((id) => id !== folderId) : [...prev, folderId],
    );
  };

  const renderEndpointRow = (status: WallEndpointStatus) => {
    const { endpoint, online: epOnline, identification } = status;
    const screenLabel = endpoint.display?.name ?? endpoint.outputId;
    const claims = computePhysicalScreenClaims(endpoint, allLayouts);
    return (
      <div
        key={endpoint.endpointId}
        className="vs-screen-row"
        draggable
        onDragStart={(event) => event.dataTransfer.setData("text/plain", endpoint.endpointId)}
      >
        <div className="vs-screen-row__info">
          <span className="vs-screen-mini" aria-hidden="true">
            {claims.map((claim) => (
              <span
                key={`${claim.wallId}:${claim.pixelRect.x}:${claim.pixelRect.y}`}
                className="vs-screen-mini__slice"
                style={{
                  left: `${claim.normRect.x * 100}%`,
                  top: `${claim.normRect.y * 100}%`,
                  width: `${claim.normRect.width * 100}%`,
                  height: `${claim.normRect.height * 100}%`,
                  background: claim.theme.hex,
                }}
              />
            ))}
          </span>
          <span className="vs-screen-row__name" title={`${screenLabel} (${endpoint.endpointId})`}>
            {screenLabel}
          </span>
        </div>

        <div className="vs-screen-row__right">
          <span className="vs-screen-row__res">
            {endpoint.pixelSize.width}×{endpoint.pixelSize.height}
          </span>
          <div className="vs-screen-row__actions">
            {onIdentifyEndpoint && endpoint.display?.canIdentify ? (
              <Button
                compact
                variant="quiet"
                disabled={busy || !epOnline || Boolean(identification)}
                aria-label={tf("devices.wall.endpoints.identifyAriaLabel", { name: screenLabel })}
                onClick={() => onIdentifyEndpoint(endpoint.endpointId)}
              >
                {t("devices.wall.endpoints.identifyAction")}
              </Button>
            ) : null}
            {onAddEndpoint ? (
              <Button
                compact
                variant="secondary"
                disabled={busy}
                aria-label={tf("devices.virtualScreen.addScreenToWallAria", { name: screenLabel })}
                onClick={() => onAddEndpoint(endpoint)}
              >
                +
              </Button>
            ) : null}
          </div>
        </div>
      </div>
    );
  };

  const renderDeviceEntry = (
    { group, attached }: { group: ManagedDeviceGroup; attached: WallEndpointStatus[] },
    keyPrefix = "",
  ) => {
    const device = group.primary;
    const enabled = device.enabled ?? true;
    const selected = Boolean(editingDevice && group.memberIds.includes(editingDevice.id));
    return (
      <div key={keyPrefix ? `${keyPrefix}:${group.key}` : group.key} className="vs-device-group">
        <Button
          compact
          variant="quiet"
          className="vs-device-group__header"
          aria-pressed={selected}
          onClick={() => setEditingDevice({ ...device, enabled })}
        >
          <span
            className={`vs-status-dot${enabled && device.online ? " vs-status-dot--online" : ""}`}
            aria-hidden="true"
          />
          <strong title={device.name}>{device.name}</strong>
        </Button>
        {attached.length > 0 ? (
          <div className="vs-device-group__screens">{attached.map(renderEndpointRow)}</div>
        ) : null}
      </div>
    );
  };

  return (
    <div className="loom-managed-devices vs-device-tree" ref={containerRef} tabIndex={-1}>
      {groupController || peerController || accountController ? (
        <div className="vs-sidebar-switcher">
          <SegmentedControl<SidebarViewMode>
            label={t("devices.managed.heading")}
            name={modeFieldName}
            value={viewMode}
            onValueChange={setViewMode}
            options={[
              { value: "nodes", label: t("devices.projectionGroups.modeNodes") },
              {
                value: "groups",
                label:
                  projectionGroups.length > 0
                    ? `${t("devices.projectionGroups.heading")} (${projectionGroups.length})`
                    : t("devices.projectionGroups.heading"),
              },
            ]}
          />
        </div>
      ) : null}

      {viewMode === "nodes" ? (
        <div className="vs-sidebar-pane">
          {peerController || accountController ? (
            <div className="vs-sidebar-head">
              <span className="vs-sidebar-head__label">
                {tf("devices.projectionGroups.localNodeCount", { count: deviceEntries.length })}
              </span>
            </div>
          ) : null}

          {loading ? (
            <Notice role="status">{t("devices.managed.loading")}</Notice>
          ) : deviceEntries.length === 0 && orphanEndpoints.length === 0 ? (
            <EmptyState title={t("devices.virtualScreen.emptyDevices")} compact />
          ) : (
            <div className="vs-device-tree__groups">
              {deviceEntries.map((entry) => renderDeviceEntry(entry))}
              {orphanEndpoints.length > 0 ? (
                <div className="vs-device-group">
                  <div className="vs-device-group__screens">{orphanEndpoints.map(renderEndpointRow)}</div>
                </div>
              ) : null}
            </div>
          )}

          <SidebarExternalNodes
            online={online}
            collapsedIds={collapsedIds}
            onToggleFolder={toggleFolder}
            peerController={peerController}
            accountController={accountController}
            onOpenPeersDialog={onOpenPeersDialog}
          />
        </div>
      ) : (
        <div className="vs-sidebar-pane">
          <div className="vs-sidebar-head">
            <span className="vs-sidebar-head__label">
              {tf("devices.projectionGroups.sidebarCount", { count: projectionGroups.length })}
            </span>
            {groupController ? (
              <Button
                ref={addGroupBtnRef}
                compact
                variant="quiet"
                disabled={!online || groupController.busy || projectionGroups.length >= 32}
                onClick={(event) => {
                  groupReturnRef.current = event.currentTarget;
                  groupController.openCreateGroup();
                }}
              >
                + {t("devices.projectionGroups.addAction")}
              </Button>
            ) : null}
          </div>

          {projectionGroups.length === 0 ? (
            <EmptyState title={t("devices.projectionGroups.emptyGroupsHint")} compact />
          ) : (
            <div className="vs-device-tree__groups">
              {partitioned.folders.map((folder) => {
                const collapsed = collapsedIds.includes(folder.group.groupId);
                return (
                  <div key={folder.group.groupId} className="vs-folder-group">
                    <div className="vs-folder-row vs-folder-row--editable">
                      <Button
                        compact
                        variant="quiet"
                        className="vs-folder-row__toggle"
                        aria-expanded={!collapsed}
                        onClick={() => toggleFolder(folder.group.groupId)}
                      >
                        <span
                          className="vs-folder-row__chevron"
                          data-collapsed={collapsed || undefined}
                          aria-hidden="true"
                        >
                          ▾
                        </span>
                        <span className="vs-folder-row__name" title={folder.group.name}>
                          {folder.group.name}
                        </span>
                      </Button>
                      <div className="vs-folder-row__right">
                        <span className="vs-folder-row__count">{folder.totalCount}</span>
                        {groupController ? (
                          <div className="vs-folder-row__actions">
                            <Button
                              compact
                              variant="quiet"
                              aria-label={tf("devices.projectionGroups.editAriaLabel", { name: folder.group.name })}
                              disabled={!online || groupController.busy}
                              onClick={(event) => {
                                groupReturnRef.current = event.currentTarget;
                                groupController.openEditGroup(folder.group);
                              }}
                            >
                              {t("devices.common.edit")}
                            </Button>
                          </div>
                        ) : null}
                      </div>
                    </div>
                    <div className="vs-folder-group__body" hidden={collapsed}>
                      {folder.localEntries.map(({ group }) => {
                        const device = group.primary;
                        const enabled = device.enabled ?? true;
                        const selected = Boolean(editingDevice && group.memberIds.includes(editingDevice.id));
                        return (
                          <div key={`${folder.group.groupId}:${group.key}`} className="vs-group-member-row">
                            <Button
                              compact
                              variant="quiet"
                              className="vs-device-group__header"
                              aria-pressed={selected}
                              onClick={() => setEditingDevice({ ...device, enabled })}
                            >
                              <span
                                className={`vs-status-dot${enabled && device.online ? " vs-status-dot--online" : ""}`}
                                aria-hidden="true"
                              />
                              <strong title={device.name}>{device.name}</strong>
                            </Button>
                            <span className="vs-member-origin">{t("devices.projectionGroups.localOriginTag")}</span>
                          </div>
                        );
                      })}
                      {folder.remoteMembers.map((member) => {
                        const originMeta = member.peerId
                          ? accountController?.projection.originTagByPeerId.get(member.peerId)
                          : undefined;
                        const fallbackTier = virtualHubTierFromPeerId(member.peerId);
                        const tier = originMeta?.tier ?? fallbackTier;
                        const tagLabel =
                          originMeta?.tag ??
                          (tier === "account"
                            ? t("devices.accountSharing.sidebar.originSameAccount")
                            : tier === "temp"
                              ? t("devices.accountSharing.sidebar.originTempShort")
                              : member.hubName);
                        const originClass =
                          tier === "account"
                            ? "vs-member-origin vs-member-origin--account"
                            : tier === "friend"
                              ? "vs-member-origin vs-member-origin--friend"
                              : tier === "temp"
                                ? "vs-member-origin vs-member-origin--temp"
                                : "vs-member-origin vs-member-origin--peer";
                        return (
                          <div key={member.key} className="vs-remote-member-row" title={member.title}>
                            <span className="vs-remote-member-row__left">
                              <span
                                className={`vs-status-dot${tier === "temp" ? " vs-status-dot--temp" : " vs-status-dot--online"}`}
                                aria-hidden="true"
                              />
                              <span className="vs-remote-member-row__name">{member.name}</span>
                            </span>
                            {tagLabel ? <span className={originClass}>{tagLabel}</span> : null}
                          </div>
                        );
                      })}
                      {folder.totalCount === 0 && groupController ? (
                        <Button
                          compact
                          variant="quiet"
                          className="vs-folder-empty-btn"
                          disabled={!online || groupController.busy}
                          onClick={(event) => {
                            groupReturnRef.current = event.currentTarget;
                            groupController.openEditGroup(folder.group);
                          }}
                        >
                          {t("devices.projectionGroups.emptyFolderAction")}
                        </Button>
                      ) : null}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      <ManagedDeviceDialogs
        controller={controller}
        groupController={groupController}
        peerController={peerController}
        accountController={accountController}
        online={online}
        resolveReturnFocus={(target) =>
          target?.isConnected && !target.closest("[hidden], [inert]") ? target : containerRef.current
        }
      />

      {groupController ? (
        <DeviceGroupDialog
          draft={groupController.groupDraft}
          choices={groupController.choices}
          peers={mergedPeers}
          busy={groupController.busy}
          online={online}
          onChange={groupController.setGroupDraft}
          onClose={groupController.closeGroupDialog}
          onSave={groupController.saveGroupDraft}
          onDelete={groupController.deleteGroup}
          resolveReturnFocus={(target) =>
            target?.isConnected && !target.closest("[hidden], [inert]")
              ? target
              : groupReturnRef.current?.isConnected
                ? groupReturnRef.current
                : addGroupBtnRef.current ?? containerRef.current
          }
        />
      ) : null}
    </div>
  );
}
