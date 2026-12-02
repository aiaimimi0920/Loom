import {
  DEFAULT_OTTER_BRIDGE_URL,
  fallbackSnapshot,
  HOOK_CANVAS_POLL_INTERVAL_MS,
  navigationItems,
  RuntimeConfig,
  SectionId,
  ShellIcon,
} from "./components/app/appShell";
import { AppLeftRail } from "./components/app/AppLeftRail";
import { AccountWorkspacePanel } from "./components/account/AccountWorkspacePanel";
import { useUnifiedAccountSession } from "./components/account/useUnifiedAccountSession";
import { ArtPanel } from "./components/art/ArtPanel";
import { ArtCreationRequest } from "./components/art/artWizardModel";
import { DeviceManagementPanel } from "./components/devices/DeviceManagementPanel";
import { AppConfirmViewport, AppToastViewport, pushAppToast } from "./components/feedback/AppFeedback";
import { OtterBridgePanel } from "./components/otter/OtterBridgePanel";
import { type WorkflowArtCreationRequest } from "./components/otter/OtterCanvasThumbnail";
import { McpPanel } from "./components/mcp/McpPanel";
import {
  SettingsAppSwitcher,
  SettingsNavigationProvider,
  SettingsSearch,
  SettingsSubheaderBar,
  ShellPageTitle,
} from "./components/settings/SettingsNavigation";
import { SettingsPanel } from "./components/settings/SettingsPanel";
import { maintainOtterBridgeAvailability } from "./services/otterBridgeAvailability";
import { startOtterBridgeWorkflowSync } from "./services/otterBridgeWorkflowSync";
import {
  getOtterCanvasRefreshTrigger,
  type OwnedCanvasSnapshot,
  updateOwnedCanvasSnapshot,
  readOtterCanvasSnapshot,
} from "./services/otterCanvas";
import { createLatestRequestGate, createSingleFlightGate } from "./services/latestRequest";
import { refreshSharedSnapshot } from "./services/snapshotRefresh";
import { startDisplayPolling } from "./services/displayPolling";
import {
  bootstrapPackagedFrameworks,
  DEFAULT_LOOM_DAEMON_URL,
  getLoomSettings,
  LoomSnapshot,
  readLoomSnapshot,
  retainAvailableSnapshotData,
  startLoomDaemon,
  waitForLoomOnline,
} from "./services/loomApi";
import { applyLoomGeneralSettings } from "./services/loomGeneralSettings";
import { isDesktopTauriShell, resolveBrowserDaemonBaseUrl } from "./services/loomRuntimeTarget";
import { useDesktopTrayEvents } from "./hooks/useDesktopTrayEvents";
import { uiText, useUiText } from "./i18n/index.ts";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { IconButton } from "@neuro/ui";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

export default function App() {
  const { t } = useUiText();
  const snapshotRequestGate = useRef(createLatestRequestGate());
  const snapshotSingleFlight = useRef(createSingleFlightGate());
  const otterCanvasRequestGate = useRef(createLatestRequestGate());
  const otterCanvasSingleFlight = useRef(createSingleFlightGate());
  const otterCanvasFlightBaseUrl = useRef<string | null>(null);
  const packagedFrameworksBootstrapBaseUrl = useRef<string | null>(null);
  const accountRefreshRef = useRef<(() => void) | null>(null);
  const appMountedRef = useRef(true);
  const [activeSection, setActiveSection] = useState<SectionId>("mcp");
  useDesktopTrayEvents(setActiveSection);
  const [railCollapsed, setRailCollapsed] = useState(() => window.matchMedia("(max-width: 820px)").matches);
  const [snapshot, setSnapshot] = useState<LoomSnapshot>(fallbackSnapshot);
  const [loading, setLoading] = useState(false);
  const [autoStartAttempted, setAutoStartAttempted] = useState(false);
  const [pendingArtCreationRequest, setPendingArtCreationRequest] = useState<ArtCreationRequest | null>(null);
  const [canvasCache, setCanvasCache] = useState<OwnedCanvasSnapshot | null>(null);
  const otterCanvas = canvasCache?.owner === snapshot.baseUrl ? canvasCache.snapshot : null;
  const [otterCanvasLoading, setOtterCanvasLoading] = useState(false);
  const [canvasFailure, setCanvasFailure] = useState<{ baseUrl: string; message: string } | null>(null);
  const otterCanvasError = canvasFailure?.baseUrl === snapshot.baseUrl ? canvasFailure.message : null;
  const [otterCanvasRefreshVersion, setOtterCanvasRefreshVersion] = useState(0);
  const [hookBridgeUrl, setOtterBridgeUrl] = useState(DEFAULT_OTTER_BRIDGE_URL);
  const otterCanvasRefreshTrigger = getOtterCanvasRefreshTrigger({
    connectionState: snapshot.connectionState,
    baseUrl: snapshot.baseUrl,
    refreshVersion: otterCanvasRefreshVersion,
  });

  useEffect(() => {
    const query = window.matchMedia("(max-width: 820px)");
    const updateRail = (event: MediaQueryListEvent) => setRailCollapsed(event.matches);
    query.addEventListener("change", updateRail);
    return () => query.removeEventListener("change", updateRail);
  }, []);

  const refreshSnapshot = useCallback(async (abortSignal?: AbortSignal): Promise<LoomSnapshot> => {
    if (!appMountedRef.current) return fallbackSnapshot;
    const result = await refreshSharedSnapshot({
      latest: snapshotRequestGate.current,
      flight: snapshotSingleFlight.current,
      signal: abortSignal,
      loading: setLoading,
      read: async () => {
        if (!isDesktopTauriShell()) {
          const baseUrl = resolveBrowserDaemonBaseUrl();
          const next = await readLoomSnapshot(baseUrl);
          return { next, nextOtterBridgeUrl: DEFAULT_OTTER_BRIDGE_URL };
        }
        let baseUrl = DEFAULT_LOOM_DAEMON_URL;
        let nextOtterBridgeUrl = DEFAULT_OTTER_BRIDGE_URL;
        try {
          const runtimeConfig = await invoke<RuntimeConfig>("resolve_loom_daemon_url");
          baseUrl = runtimeConfig.loomDaemonUrl || DEFAULT_LOOM_DAEMON_URL;
          nextOtterBridgeUrl = runtimeConfig.hookBridgeUrl || DEFAULT_OTTER_BRIDGE_URL;
        } catch {
          baseUrl = DEFAULT_LOOM_DAEMON_URL;
        }
        const next = await readLoomSnapshot(baseUrl);
        return { next, nextOtterBridgeUrl };
      },
      apply: ({ next, nextOtterBridgeUrl }) => {
        setOtterBridgeUrl(nextOtterBridgeUrl);
        setSnapshot((previous) => retainAvailableSnapshotData(previous, next));
      },
    });
    return result.next;
  }, []);

  const refresh = useCallback(async (): Promise<void> => {
    accountRefreshRef.current?.();
    await refreshSnapshot();
  }, [refreshSnapshot]);

  const refreshOtterCanvas = useCallback(async (baseUrl: string) => {
    if (otterCanvasFlightBaseUrl.current !== baseUrl) {
      otterCanvasFlightBaseUrl.current = baseUrl;
      otterCanvasRequestGate.current.invalidate();
      otterCanvasSingleFlight.current.invalidate();
    }
    await otterCanvasSingleFlight.current.run(async () => {
      const requestToken = otterCanvasRequestGate.current.begin();
      setOtterCanvasLoading(true);
      try {
        const next = await readOtterCanvasSnapshot(baseUrl);
        if (otterCanvasRequestGate.current.isCurrent(requestToken)) {
          setCanvasCache((previous) => updateOwnedCanvasSnapshot(previous, baseUrl, next));
          setCanvasFailure(null);
        }
      } catch (error) {
        if (otterCanvasRequestGate.current.isCurrent(requestToken)) {
          setCanvasFailure({ baseUrl, message: error instanceof Error ? error.message : uiText("otter.canvas.readFailed") });
        }
      } finally {
        if (otterCanvasRequestGate.current.isCurrent(requestToken)) {
          setOtterCanvasLoading(false);
        }
      }
    });
  }, []);

  const startLocalService = async (abortSignal?: AbortSignal) => {
    if (!isDesktopTauriShell()) {
      await refreshSnapshot(abortSignal).catch(() => undefined);
      return;
    }
    try {
      await startLoomDaemon();
      if (abortSignal?.aborted) return;
      await waitForLoomOnline(refreshSnapshot);
    } catch {
      if (!abortSignal?.aborted) {
        await refreshSnapshot(abortSignal).catch(() => undefined);
      }
    }
  };

  useEffect(() => {
    const abortController = new AbortController();
    appMountedRef.current = true;
    setAutoStartAttempted(true);
    void startLocalService(abortController.signal);
    return () => {
      appMountedRef.current = false;
      abortController.abort();
      snapshotRequestGate.current.invalidate();
      snapshotSingleFlight.current.invalidate();
      otterCanvasRequestGate.current.invalidate();
      otterCanvasSingleFlight.current.invalidate();
    };
  }, []);

  useEffect(() => {
    if (snapshot.connectionState !== "online") return;
    let cancelled = false;
    void getLoomSettings(snapshot.baseUrl)
      .then(async (settings) => {
        if (cancelled) return;
        applyLoomGeneralSettings(settings.general);
        if (isDesktopTauriShell()) {
          await invoke("apply_loom_general_settings", {
            settings: { minimizeToTray: settings.general.minimize_to_tray },
          });
        }
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [snapshot.baseUrl, snapshot.connectionState]);

  useEffect(() => {
    if (otterCanvasRefreshTrigger === null) {
      otterCanvasFlightBaseUrl.current = null;
      otterCanvasRequestGate.current.invalidate();
      otterCanvasSingleFlight.current.invalidate();
      setOtterCanvasLoading(false);
      return;
    }
    void refreshOtterCanvas(snapshot.baseUrl);
  }, [otterCanvasRefreshTrigger, refreshOtterCanvas, snapshot.baseUrl]);

  // Auto-sync the Otter canvas while online. Otter persists position and image
  // edits to session.json without always emitting a bridge broadcast, so poll
  // the snapshot on an interval. The daemon returns a cheap content revision and
  // keepNewestOtterCanvasSnapshot dedupes by revision, so an unchanged canvas
  // does not cause a re-render or reload previews.
  useEffect(() => {
    if (otterCanvasRefreshTrigger === null || activeSection !== "otter-bridge") {
      return;
    }
    return startDisplayPolling(() => {
      void refreshOtterCanvas(snapshot.baseUrl);
    }, HOOK_CANVAS_POLL_INTERVAL_MS);
  }, [activeSection, otterCanvasRefreshTrigger, refreshOtterCanvas, snapshot.baseUrl]);

  useEffect(() => {
    if (
      autoStartAttempted ||
      loading ||
      snapshot.connectionState !== "offline" ||
      snapshot.checkedAt === fallbackSnapshot.checkedAt
    ) {
      return;
    }
    setAutoStartAttempted(true);
    void startLocalService();
  }, [autoStartAttempted, loading, snapshot.connectionState, snapshot.checkedAt]);

  useEffect(() => {
    if (
      !isDesktopTauriShell() ||
      snapshot.connectionState !== "online" ||
      packagedFrameworksBootstrapBaseUrl.current === snapshot.baseUrl
    ) {
      return;
    }
    packagedFrameworksBootstrapBaseUrl.current = snapshot.baseUrl;
    let cancelled = false;
    void (async () => {
      let lastError: unknown = null;
      for (let attempt = 0; attempt < 3; attempt += 1) {
        if (cancelled) return;
        try {
          const result = await bootstrapPackagedFrameworks(snapshot.baseUrl);
          if (!cancelled && result.applied) {
            await refresh();
          }
          return;
        } catch (error) {
          lastError = error;
          if (attempt < 2) {
            await new Promise((resolve) => window.setTimeout(resolve, 1000 * (attempt + 1)));
          }
        }
      }
      if (!cancelled) {
        pushAppToast({
          level: "error",
          text: lastError instanceof Error ? lastError.message : uiText("shell.packagedFrameworksBootstrapFailed"),
        });
      }
    })();
    return () => {
      cancelled = true;
      if (packagedFrameworksBootstrapBaseUrl.current === snapshot.baseUrl) {
        packagedFrameworksBootstrapBaseUrl.current = null;
      }
    };
  }, [refresh, snapshot.baseUrl, snapshot.connectionState]);

  // Keep the daemon-owned bridge alive; WebSocket retries alone cannot recover
  // when a transient startup failure leaves the listener stopped.
  useEffect(() => {
    if (snapshot.connectionState !== "online") return;
    const availability = maintainOtterBridgeAvailability({
      baseUrl: snapshot.baseUrl,
      websocketUrl: hookBridgeUrl,
    });
    return () => availability.dispose();
  }, [hookBridgeUrl, snapshot.connectionState, snapshot.baseUrl]);

  useEffect(() => {
    if (snapshot.connectionState !== "online" || typeof window === "undefined") {
      return;
    }
    const sync = startOtterBridgeWorkflowSync({
      refresh,
      invalidateOtterCanvas: () => {
        setOtterCanvasRefreshVersion((version) => version + 1);
      },
    });

    return () => {
      sync.dispose();
    };
  }, [refresh, snapshot.connectionState]);

  const openWorkflowArtCreator = useCallback((request: WorkflowArtCreationRequest) => {
    setPendingArtCreationRequest({
      requestId: `${request.workflowId}-${Date.now()}`,
      mode: "workflow",
      repositoryName: request.tool.id,
      name: request.tool.name || request.workflowName,
      description: request.tool.description || uiText("otter.workflowArt.defaultDescription"),
      workflowId: request.workflowId,
      templateTool: request.tool,
    });
    setActiveSection("registry");
  }, []);

  const handleArtCreationRequestHandled = useCallback(() => {
    setPendingArtCreationRequest(null);
  }, []);

  const activeNavigation = useMemo(
    () => navigationItems.find((item) => item.id === activeSection) ?? navigationItems[0],
    [activeSection],
  );

  const runWindowCommand = useCallback(async (command: "minimize" | "toggle-maximize" | "close"): Promise<void> => {
    try {
      const currentWindow = getCurrentWindow();
      if (command === "minimize") await currentWindow.minimize();
      if (command === "toggle-maximize") await currentWindow.toggleMaximize();
      if (command === "close") await currentWindow.close();
    } catch {
      // Browser previews do not expose a native Tauri window.
    }
  }, []);

  const isSettings = activeSection === "settings";
  const isAccount = activeSection === "account";
  const isDevices = activeSection === "devices";
  const isCanvas = activeSection === "otter-bridge";
  const isTooling = activeSection === "registry" || isCanvas;
  const accountSession = useUnifiedAccountSession(snapshot.baseUrl, snapshot.connectionState === "online");
  const [accountRefreshTick, setAccountRefreshTick] = useState(0);
  accountRefreshRef.current = isAccount
    ? () => {
        void accountSession.refreshSession();
        setAccountRefreshTick((tick) => tick + 1);
      }
    : null;
  const shellClassName = `desktop-shell${railCollapsed ? " desktop-shell--rail-collapsed" : ""}${isSettings ? " desktop-shell--settings" : ""}${isDevices ? " desktop-shell--devices" : ""}`;
  const panelClass = isSettings || isAccount || isDevices ? "workspace-panel workspace-panel--settings" : isTooling ? "workspace-panel workspace-panel--tooling" : "workspace-panel";
  const scrollClass = isDevices
    ? "workspace-scroll workspace-scroll--devices"
    : isSettings || isAccount
      ? "workspace-scroll workspace-scroll--settings"
      : isCanvas
        ? "workspace-scroll workspace-scroll--tooling workspace-scroll--canvas"
        : isTooling
          ? "workspace-scroll workspace-scroll--tooling"
          : "workspace-scroll";

  return (
    <SettingsNavigationProvider>
      <main className={shellClassName}>
        <AppToastViewport />
        <AppConfirmViewport />
        <header className="app-titlebar">
          <div
            className="app-titlebar__drag-region"
            data-tauri-drag-region={isDesktopTauriShell() || undefined}
            onDoubleClick={isDesktopTauriShell() ? () => void runWindowCommand("toggle-maximize") : undefined}
          >
            {isSettings || isAccount ? (
              <IconButton
                className="app-titlebar__back"
                variant="quiet"
                label={t("shell.titlebar.backToMcp")}
                title={t("shell.titlebar.backToMcp")}
                onDoubleClick={(event) => event.stopPropagation()}
                onClick={() => setActiveSection("mcp")}
              >
                <ShellIcon kind="back" />
              </IconButton>
            ) : null}
            {isSettings ? (
              <div className="app-titlebar__app-switcher" onDoubleClick={(event) => event.stopPropagation()}>
                <SettingsAppSwitcher />
              </div>
            ) : (
              <ShellPageTitle title={t(activeNavigation.labelKey)} settings={isSettings} />
            )}
          </div>
          <div className="app-titlebar__controls">
            {isSettings ? (
              <div className="app-titlebar__settings-tools">
                <SettingsSearch />
              </div>
            ) : null}
            <IconButton
              className="loom-window-control loom-window-control--refresh"
              variant="quiet"
              label={t("common.refresh")}
              title={t("common.refresh")}
              loading={loading}
              onClick={() => void refresh()}
            >
              <ShellIcon kind="refresh" />
            </IconButton>
            {isDesktopTauriShell() ? <><IconButton
              className="loom-window-control"
              variant="quiet"
              label={t("shell.window.minimize")}
              title={t("shell.window.minimize")}
              onClick={() => void runWindowCommand("minimize")}
            >
              <ShellIcon kind="minimize" />
            </IconButton>
            <IconButton
              className="loom-window-control"
              variant="quiet"
              label={t("shell.window.toggleMaximize")}
              title={t("shell.window.toggleMaximize")}
              onClick={() => void runWindowCommand("toggle-maximize")}
            >
              <ShellIcon kind="maximize" />
            </IconButton>
            <IconButton
              className="loom-window-control loom-window-control--close"
              variant="quiet"
              label={t("common.close")}
              title={t("common.close")}
              onClick={() => void runWindowCommand("close")}
            >
              <ShellIcon kind="close" />
            </IconButton></> : null}
          </div>
        </header>

        <AppLeftRail
          activeSection={activeSection}
          railCollapsed={railCollapsed}
          accountSession={accountSession}
          onToggleRail={() => setRailCollapsed((collapsed) => !collapsed)}
          setActiveSection={setActiveSection}
        />

        <section className={panelClass}>
          {isSettings ? <SettingsSubheaderBar /> : null}
          <div className={scrollClass}>
            {activeSection === "mcp" && (
              <McpPanel servers={snapshot.mcpServers} baseUrl={snapshot.baseUrl} refresh={refresh} />
            )}
            {activeSection === "registry" && (
              <ArtPanel
                tools={snapshot.tools}
                mcpServers={snapshot.mcpServers}
                workflows={snapshot.workflows}
                baseUrl={snapshot.baseUrl}
                online={snapshot.connectionState === "online"}
                refresh={refresh}
                pendingCreationRequest={pendingArtCreationRequest}
                onCreationRequestHandled={handleArtCreationRequestHandled}
              />
            )}
            {activeSection === "otter-bridge" && (
              <OtterBridgePanel
                baseUrl={snapshot.baseUrl}
                otterCanvas={otterCanvas}
                otterCanvasError={otterCanvasError}
                tools={snapshot.tools}
                onCreateWorkflowArt={openWorkflowArtCreator}
              />
            )}
            {activeSection === "devices" && (
              <DeviceManagementPanel baseUrl={snapshot.baseUrl} online={snapshot.connectionState === "online"} />
            )}
            {isSettings && <SettingsPanel snapshot={snapshot} />}
            {isAccount && (
              <AccountWorkspacePanel
                baseUrl={snapshot.baseUrl}
                online={snapshot.connectionState === "online"}
                session={accountSession}
                refreshTick={accountRefreshTick}
              />
            )}
          </div>
        </section>
      </main>
    </SettingsNavigationProvider>
  );
}
