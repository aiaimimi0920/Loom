// Unified single-screen Devices & Virtual Screens workbench with popup policy/projection/sharing modals.
import { Button, Dialog, Notice, Switch } from "@neuro/ui";
import { useEffect, useMemo, useRef, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import { parseWallLayout } from "../../services/loomApi/wallValidation.ts";
import type { WallEndpoint, WallLayout } from "../../services/loomApi/wallTypes.ts";
import { randomId } from "../../services/randomId.ts";
import { themeForColor } from "../../services/virtualScreenGeometry.ts";
import { pushAppToast, requestAppConfirmation } from "../feedback/AppFeedback.tsx";
import { AccountSharingDialog } from "./AccountSharingDialog.tsx";
import { ManagedDevicesPanel } from "./ManagedDevicesPanel";
import { OtterConnectionDialog } from "./OtterConnectionSettings";
import { ProjectionPeersPanel } from "./ProjectionPeersPanel";
import { ProjectionSettingsPanel } from "./ProjectionSettingsPanel";
import { useAccountSharingController } from "./useAccountSharingController.ts";
import { useDeviceGroupsController } from "./useDeviceGroupsController";
import { useManagedDevicesController } from "./useManagedDevicesController";
import { usePeerBridgeController } from "./usePeerBridgeController";
import { useWallCatalog } from "./useWallCatalog.ts";
import { VirtualScreenCanvas } from "./VirtualScreenCanvas.tsx";
import { VirtualScreenInspectorDrawer } from "./VirtualScreenInspectorDrawer.tsx";
import { VirtualScreenTabsBar } from "./VirtualScreenTabsBar.tsx";
import { WallContentControlDialog } from "./WallContentControlDialog.tsx";
import { addWallTile, boundingWall } from "./wallDraft.ts";

export { deviceKindLabels } from "./useManagedDevicesController";
export { CredentialFieldDialog } from "../security/CredentialFieldDialog";

export function DeviceManagementPanel(props: { baseUrl: string; online: boolean }) {
  const { t, tf } = useUiText();
  const deviceController = useManagedDevicesController(props);
  const peerController = usePeerBridgeController(props);
  const accountController = useAccountSharingController({
    baseUrl: props.baseUrl,
    online: props.online,
    workbenchGroups: deviceController.workbenchGroups,
  });

  const mergedPeers = useMemo(
    () => [...peerController.peers, ...accountController.projection.peers],
    [peerController.peers, accountController.projection.peers],
  );
  const mergedLivePeers = useMemo(
    () => [...peerController.livePeers, ...accountController.projection.livePeers],
    [peerController.livePeers, accountController.projection.livePeers],
  );

  const groupController = useDeviceGroupsController({
    baseUrl: props.baseUrl,
    online: props.online,
    workbenchGroups: deviceController.workbenchGroups,
    peers: mergedPeers,
    livePeers: mergedLivePeers,
  });
  const catalog = useWallCatalog(props.baseUrl, props.online);

  const [policyOpen, setPolicyOpen] = useState(false);
  const [peersOpen, setPeersOpen] = useState(false);
  const [rulesOpen, setRulesOpen] = useState(false);
  const [contentDialogOpen, setContentDialogOpen] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [partitionSnap, setPartitionSnap] = useState(true);
  const [drawingFrame, setDrawingFrame] = useState(false);
  const [selectedTileId, setSelectedTileId] = useState<string | null>(null);
  const [croppingTileId, setCroppingTileId] = useState<string | null>(null);
  const [fitTrigger, setFitTrigger] = useState(0);
  const [zoomPercent, setZoomPercent] = useState(100);
  const [saving, setSaving] = useState(false);

  const approveBtnRef = useRef<HTMLButtonElement>(null);
  const accountBtnRef = useRef<HTMLButtonElement>(null);
  const peersReturnRef = useRef<HTMLElement | null>(null);
  const rulesBtnRef = useRef<HTMLButtonElement>(null);
  const policyBtnRef = useRef<HTMLButtonElement>(null);
  const contentReturnRef = useRef<HTMLElement | null>(null);
  const generation = useRef(0);

  useEffect(() => {
    generation.current += 1;
    setPolicyOpen(false);
    setPeersOpen(false);
    setRulesOpen(false);
    setContentDialogOpen(false);
    setDrawingFrame(false);
    setCroppingTileId(null);
    setSaving(false);
    return () => {
      generation.current += 1;
    };
  }, [props.baseUrl, props.online]);

  // Auto-select the first virtual screen (or create an initial draft when empty) once state loads.
  useEffect(() => {
    if (!catalog.state || catalog.draft) return;
    if (catalog.state.layouts.length > 0) {
      catalog.select(catalog.state.layouts[0]);
    } else {
      catalog.select();
    }
  }, [catalog.state, catalog.draft]);

  const activeLayout: WallLayout | null = useMemo(() => {
    if (!catalog.draft) return null;
    const raw = catalog.draft.layout;
    if (raw.name && raw.color) return raw;
    const savedIndex = Math.max(0, catalog.state?.layouts.findIndex((item) => item.wallId === raw.wallId) ?? 0);
    return {
      ...raw,
      name: raw.name ?? tf("devices.virtualScreen.defaultName", { index: savedIndex + 1 }),
      color: raw.color ?? themeForColor(undefined, savedIndex).hex,
    };
  }, [catalog.draft, catalog.state, tf]);

  const allLayouts = useMemo(() => {
    const persisted = catalog.state?.layouts ?? [];
    if (!activeLayout) return persisted;
    const exists = persisted.some((item) => item.wallId === activeLayout.wallId);
    return exists
      ? persisted.map((item) => (item.wallId === activeLayout.wallId ? activeLayout : item))
      : [...persisted, activeLayout];
  }, [catalog.state?.layouts, activeLayout]);

  const endpointsById = useMemo(() => {
    const map = new Map<string, WallEndpoint>();
    for (const entry of catalog.state?.endpoints ?? []) map.set(entry.endpoint.endpointId, entry.endpoint);
    return map;
  }, [catalog.state?.endpoints]);

  const hostGroups = deviceController.workbenchGroups;
  const deviceNamesByEndpoint = useMemo(() => {
    const map = new Map<string, string>();
    for (const entry of catalog.state?.endpoints ?? []) {
      const group = hostGroups.find((g) => g.memberIds.includes(entry.endpoint.deviceId));
      if (group) map.set(entry.endpoint.endpointId, group.primary.name);
    }
    return map;
  }, [catalog.state?.endpoints, hostGroups]);

  const confirmSwitchIfDirty = async (action: () => void) => {
    const current = generation.current;
    if (
      catalog.draft?.dirty &&
      catalog.draft.persisted &&
      !(await requestAppConfirmation({
        title: t("devices.wall.confirmAbandon.title"),
        message: t("devices.wall.confirmAbandon.message"),
        confirmLabel: t("devices.wall.confirmAbandon.confirm"),
      }))
    ) {
      return;
    }
    if (current !== generation.current) return;
    setSelectedTileId(null);
    setCroppingTileId(null);
    setDrawingFrame(false);
    action();
  };

  const handleSave = async () => {
    if (!activeLayout || !catalog.draft || saving) return;
    const current = generation.current;
    catalog.edit(activeLayout);
    setSaving(true);
    try {
      const ok = await catalog.save(0);
      if (ok && current === generation.current) {
        pushAppToast({ level: "info", text: t("devices.common.saved") });
      }
    } finally {
      if (current === generation.current) setSaving(false);
    }
  };

  const handleDeleteWall = async () => {
    if (!catalog.draft) return;
    if (!catalog.draft.persisted) {
      const fallback = catalog.state?.layouts[0];
      if (fallback) catalog.select(fallback);
      return;
    }
    const current = generation.current;
    if (
      !(await requestAppConfirmation({
        title: t("devices.wall.confirmDelete.title"),
        message: t("devices.wall.confirmDelete.message"),
        confirmLabel: t("devices.wall.confirmDelete.confirm"),
      })) ||
      current !== generation.current
    ) {
      return;
    }
    await catalog.remove();
  };

  const handleAddEndpoint = (endpoint: WallEndpoint, dropWorld?: { x: number; y: number }) => {
    if (!activeLayout) return;
    const next = addWallTile(activeLayout, endpoint, dropWorld);
    catalog.edit(next);
    const newest = next.tiles.at(-1);
    if (newest) setSelectedTileId(newest.tileId);
  };

  let layoutInvalid = "";
  if (activeLayout && catalog.draft?.dirty) {
    try {
      parseWallLayout(activeLayout);
    } catch (err) {
      layoutInvalid = err instanceof Error ? err.message : t("devices.wall.error.invalidLayout");
    }
  }

  const activeColorIndex = Math.max(0, allLayouts.findIndex((item) => item.wallId === activeLayout?.wallId));
  const selectedTile = activeLayout?.tiles.find((item) => item.tileId === selectedTileId) ?? null;
  const totalPendingCount =
    deviceController.pending.length + peerController.pendingPeers.length + accountController.pendingFriends.length;

  return (
    <section className="vs-workbench-root">
      <header className="vs-topbar">
        <div className="vs-topbar__left">
          <strong>{t("devices.tabs.devices")}</strong>
          <span className="vs-topbar__count">{hostGroups.length}</span>
          <Button
            ref={approveBtnRef}
            compact
            variant={totalPendingCount > 0 ? "primary" : "secondary"}
            className={totalPendingCount === 0 ? "vs-approve-btn vs-approve-btn--idle" : "vs-approve-btn"}
            onClick={() => {
              deviceController.setSelectedPendingIds(deviceController.pending.map((item) => item.id));
              peerController.setSelectedPendingPeerIds(peerController.pendingPeers.map((item) => item.peerId));
              accountController.setSelectedPendingFriendIds(
                accountController.pendingFriends.map((item) => item.requestId),
              );
              deviceController.setApprovalDialogOpen(true);
            }}
          >
            {tf("devices.managed.approveWithCount", { count: totalPendingCount })}
          </Button>
        </div>

        <div className="vs-topbar__actions">
          <Button
            ref={accountBtnRef}
            compact
            variant="quiet"
            onClick={() => accountController.openDialog()}
          >
            {t("devices.accountSharing.buttonLabel")}
          </Button>
          <Button ref={rulesBtnRef} compact variant="quiet" onClick={() => setRulesOpen(true)}>
            {t("devices.tabs.projectionSettings")}
          </Button>
          <Button ref={policyBtnRef} compact variant="secondary" onClick={() => setPolicyOpen(true)}>
            {t("devices.otterConnection.heading")}
          </Button>
        </div>
      </header>

      <div className="vs-workbench-body">
        <aside className="vs-workbench-sidebar">
          <ManagedDevicesPanel
            controller={deviceController}
            groupController={groupController}
            peerController={peerController}
            accountController={accountController}
            online={props.online}
            endpoints={catalog.state?.endpoints ?? []}
            allLayouts={allLayouts}
            busy={catalog.busy}
            onAddEndpoint={(endpoint) => handleAddEndpoint(endpoint)}
            onIdentifyEndpoint={(endpointId) => void catalog.identify(endpointId)}
            onOpenPeersDialog={(trigger) => {
              peersReturnRef.current = trigger;
              setPeersOpen(true);
            }}
          />
        </aside>

        <div className="vs-workbench-main">
          <div className="vs-canvas-bar">
            <VirtualScreenTabsBar
              allLayouts={allLayouts}
              activeWallId={activeLayout?.wallId}
              catalogState={catalog.state}
              busy={catalog.busy}
              onSelectPersisted={(layout) => void confirmSwitchIfDirty(() => catalog.select(layout))}
              onCreateDraft={(nextLayout) =>
                void confirmSwitchIfDirty(() => {
                  catalog.select(nextLayout);
                  catalog.edit(nextLayout);
                })
              }
            />

            <div className="vs-canvas-bar__tools">
              <Switch
                label={t("devices.virtualScreen.partitionSnap")}
                checked={partitionSnap}
                onChange={(event) => setPartitionSnap(event.target.checked)}
              />
              <Button
                compact
                variant={drawingFrame ? "primary" : "quiet"}
                disabled={!activeLayout}
                onClick={() => {
                  setCroppingTileId(null);
                  setDrawingFrame((prev) => !prev);
                }}
              >
                {t("devices.virtualScreen.drawFrame")}
              </Button>
              <Button
                compact
                variant="quiet"
                disabled={!activeLayout || activeLayout.tiles.length === 0}
                onClick={() => {
                  if (!activeLayout || activeLayout.tiles.length === 0) return;
                  catalog.edit({
                    ...activeLayout,
                    bounds: boundingWall(activeLayout.tiles.map((t) => t.rect)),
                  });
                }}
              >
                {t("devices.virtualScreen.fitFrame")}
              </Button>
              <Button
                compact
                variant="quiet"
                className="vs-zoom-btn"
                title={t("devices.virtualScreen.resetViewTitle")}
                onClick={() => setFitTrigger((n) => n + 1)}
              >
                {zoomPercent}%
              </Button>
              <Button
                compact
                variant={drawerOpen ? "secondary" : "quiet"}
                onClick={() => setDrawerOpen((prev) => !prev)}
              >
                {t("devices.virtualScreen.parameters")}
              </Button>
              <Button
                compact
                className="vs-save-btn"
                variant={catalog.draft?.dirty ? "primary" : "secondary"}
                loading={saving}
                disabled={!catalog.draft?.dirty || !props.online || catalog.busy || Boolean(layoutInvalid)}
                onClick={() => void handleSave()}
              >
                {t("devices.common.save")}
              </Button>
            </div>
          </div>

          <div className="vs-canvas-stage-wrap">
            {catalog.error || layoutInvalid ? (
              <div className="vs-canvas-alerts">
                {catalog.error ? <Notice tone="danger">{catalog.error}</Notice> : null}
                {layoutInvalid ? <Notice tone="warning">{layoutInvalid}</Notice> : null}
              </div>
            ) : null}
            {activeLayout ? (
              <>
                <VirtualScreenCanvas
                  layout={activeLayout}
                  colorIndex={activeColorIndex}
                  allLayouts={allLayouts}
                  endpointsById={endpointsById}
                  deviceNamesByEndpoint={deviceNamesByEndpoint}
                  selectedTileId={selectedTileId}
                  onSelectTile={setSelectedTileId}
                  croppingTileId={croppingTileId}
                  onCroppingTileChange={setCroppingTileId}
                  drawingFrame={drawingFrame}
                  onDrawingFrameChange={setDrawingFrame}
                  partitionSnap={partitionSnap}
                  fitTrigger={fitTrigger}
                  onOpenDrawer={() => setDrawerOpen(true)}
                  onChangeLayout={(next) => catalog.edit(next)}
                  onDropEndpoint={(endpointId, dropWorld) => {
                    const ep = endpointsById.get(endpointId);
                    if (ep) handleAddEndpoint(ep, dropWorld);
                  }}
                  onZoomPercentChange={setZoomPercent}
                />
                <VirtualScreenInspectorDrawer
                  open={drawerOpen}
                  onClose={() => setDrawerOpen(false)}
                  layout={activeLayout}
                  colorIndex={activeColorIndex}
                  persisted={Boolean(catalog.draft?.persisted)}
                  canDelete={(catalog.state?.layouts.length ?? 0) > 0}
                  busy={catalog.busy}
                  selectedTile={selectedTile}
                  selectedEndpoint={selectedTile ? endpointsById.get(selectedTile.endpointId) : undefined}
                  onChangeLayout={(next) => catalog.edit(next)}
                  onDeleteWall={() => void handleDeleteWall()}
                  onDuplicateTile={() => {
                    if (!selectedTile) return;
                    const copy = {
                      ...selectedTile,
                      tileId: `tile-${randomId()}`,
                      rect: {
                        ...selectedTile.rect,
                        x: selectedTile.rect.x + 160,
                        y: selectedTile.rect.y + 160,
                      },
                    };
                    catalog.edit({ ...activeLayout, tiles: [...activeLayout.tiles, copy] });
                    setSelectedTileId(copy.tileId);
                  }}
                  onOpenContentDialog={(trigger) => {
                    contentReturnRef.current = trigger;
                    setContentDialogOpen(true);
                  }}
                />
              </>
            ) : null}
          </div>
        </div>
      </div>

      <AccountSharingDialog
        controller={accountController}
        localGroups={hostGroups}
        resolveReturnFocus={(target) =>
          target?.isConnected && !target.closest("[hidden], [inert]") ? target : accountBtnRef.current
        }
      />

      <OtterConnectionDialog
        open={policyOpen}
        onOpenChange={setPolicyOpen}
        baseUrl={props.baseUrl}
        online={props.online}
        resolveReturnFocus={(target) =>
          target?.isConnected && !target.closest("[hidden], [inert]") ? target : policyBtnRef.current
        }
      />

      {peersOpen ? (
        <Dialog
          open
          title={t("devices.projectionPeers.heading")}
          className="loom-device-dialog loom-projection-dialog"
          resolveReturnFocus={(target) =>
            target?.isConnected && !target.closest("[hidden], [inert]") ? target : peersReturnRef.current
          }
          onOpenChange={(open) => {
            setPeersOpen(open);
            if (!open) void groupController.reload();
          }}
        >
          <ProjectionPeersPanel
            key={props.baseUrl + String(props.online)}
            {...props}
            peerController={peerController}
            onOpenAccessPolicy={() => {
              setPeersOpen(false);
              setPolicyOpen(true);
            }}
          />
        </Dialog>
      ) : null}

      {rulesOpen ? (
        <Dialog
          open
          title={t("devices.tabs.projectionSettings")}
          className="loom-device-dialog loom-projection-dialog"
          resolveReturnFocus={(target) =>
            target?.isConnected && !target.closest("[hidden], [inert]") ? target : rulesBtnRef.current
          }
          onOpenChange={(open) => {
            setRulesOpen(open);
            if (!open) void groupController.reload();
          }}
        >
          <ProjectionSettingsPanel key={props.baseUrl + String(props.online)} {...props} extraDevices={accountController.projection.choices} />
        </Dialog>
      ) : null}

      {activeLayout ? (
        <WallContentControlDialog
          open={contentDialogOpen}
          onOpenChange={setContentDialogOpen}
          baseUrl={props.baseUrl}
          online={props.online}
          busy={catalog.busy}
          state={catalog.state}
          layout={activeLayout}
          persisted={Boolean(catalog.draft?.persisted)}
          sources={catalog.inventory.sources}
          sourcesLoading={catalog.sourcesLoading}
          onRefreshSources={catalog.refreshSources}
          onPresent={catalog.present}
          onChange={(next) => catalog.edit(next)}
          resolveReturnFocus={(target) =>
            target?.isConnected && !target.closest("[hidden], [inert]") ? target : contentReturnRef.current
          }
        />
      ) : null}
    </section>
  );
}
