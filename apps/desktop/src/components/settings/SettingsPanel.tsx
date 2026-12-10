// Coordinates single-panel Settings workspace across Loom and Otter without nested accordions.
import { useEffect } from "react";
import { Button, TabPanel } from "@neuro/ui";
import { LOOM_TRAY_LANGUAGE_DOM_EVENT } from "../../hooks/useDesktopTrayEvents";
import { parsePersistedDisplayLanguage, useUiText } from "../../i18n/index.ts";
import { LoomSnapshot } from "../../services/loomApi";
import { AboutPanel } from "./AboutPanel";
import { ConnectionModeSettingsPanel } from "./ConnectionModeSettingsPanel";
import { LoomSettingsSections } from "./LoomSettingsSections";
import { OtterGeneralSettingsPanel } from "./OtterGeneralSettingsPanel";
import { OtterPinInteraction } from "./OtterPinInteraction";
import { OtterShortcutSettings } from "./OtterShortcutSettings";
import { OTTER_UNIFIED_SHORTCUTS, parseChordFromKeyString } from "./otterShortcutCatalog";
import { NetworkSettingsPanel, OtterCacheSettingsPanel } from "./SettingsPanels";
import { SettingsAppSwitcher, SettingsSubheaderBar, useSettingsNavigation } from "./SettingsNavigation";
import { QuickBindingDialog, ShortcutEditDialog } from "./SettingsShortcutDialogs";
import type { SettingsSectionId } from "./settingsModel";
import { useOtterTargetSettings } from "./useOtterTargetSettings";
import { useSettingsPanelController } from "./useSettingsPanelController";

export function SettingsPanel({ snapshot }: { snapshot: LoomSnapshot }) {
  const { t, tf } = useUiText();
  const navigation = useSettingsNavigation();
  const controller = useSettingsPanelController({ snapshot });
  const {
    activeSettingsApp,
    appDiagnostics,
    checkApplicationUpdate,
    clearOtterCache,
    connectionSwitching,
    draft,
    openApplicationLog,
    openRepository,
    openSettingsSection,
    otterCacheBusyKind,
    otterCacheLoading,
    otterCacheSnapshot,
    settingsReady,
    settingsLoadError,
    retrySettingsLoad,
    setDraft,
    updateNetworkDraft,
    updateOtterCacheDraft,
    updateOtterGeneralDraft,
  } = controller;

  const online = snapshot.connectionState === "online";
  const otterTargetState = useOtterTargetSettings({
    baseUrl: snapshot.baseUrl,
    online,
    active: settingsReady && activeSettingsApp === "hook",
    fallbackLanguage: draft.general.language,
    hookTheme: draft.hook_general.theme,
    hookCloseToTray: draft.hook_general.close_to_tray,
    onUpdateGlobalGeneral: updateOtterGeneralDraft,
  });

  // Only an explicit edit may send a policy request. Hydration, polling and target changes are reads.
  const applyOtterShortcut = (sourceId: string, keys: string) => {
    if (!online || !settingsReady || activeSettingsApp !== "hook") return;
    const action = OTTER_UNIFIED_SHORTCUTS.find((item) => item.sourceId === sourceId && item.policyAction)?.policyAction;
    const chord = parseChordFromKeyString(keys);
    if (action && chord) void otterTargetState.syncPolicyActionChord(action, chord);
  };

  const locked = connectionSwitching || !settingsReady;
  const navigationLocked = connectionSwitching || (!settingsReady && settingsLoadError === null);
  const setNavigationLocked = navigation?.setLocked;

  useEffect(() => {
    setNavigationLocked?.(navigationLocked);
    return () => setNavigationLocked?.(false);
  }, [navigationLocked, setNavigationLocked]);

  useEffect(() => {
    const onTrayLanguage = (event: Event) => {
      const language = parsePersistedDisplayLanguage((event as CustomEvent<string>).detail);
      setDraft((current) =>
        current.general.language === language ? current : { ...current, general: { ...current.general, language } },
      );
    };
    window.addEventListener(LOOM_TRAY_LANGUAGE_DOM_EVENT, onTrayLanguage);
    return () => window.removeEventListener(LOOM_TRAY_LANGUAGE_DOM_EVENT, onTrayLanguage);
  }, [setDraft]);

  useEffect(() => {
    if (!navigation?.target) return;
    const frame = window.requestAnimationFrame(() => {
      const node = document.querySelector<HTMLElement>(`[data-setting-id="${navigation.target?.id}"]`);
      node?.scrollIntoView?.({ block: "center", behavior: "instant" });
      node?.focus({ preventScroll: true });
    });
    return () => window.cancelAnimationFrame(frame);
  }, [navigation?.target]);

  const activeCategory: SettingsSectionId = openSettingsSection ?? "general";
  const pinTargetId = otterTargetState.devices.find((device) => device.id === otterTargetState.otterTarget)?.id ?? null;
  const isStackedMcpCards = activeSettingsApp === "loom" && activeCategory === "mcp";
  const contentClassName = isStackedMcpCards
    ? "settings-workspace__content settings-workspace__content--flat"
    : "settings-workspace__content";

  return (
    <>
      <section className="settings-page settings-workspace" aria-label={t("settings.page.title")}>
        {!navigation ? (
          <header className="settings-workspace__standalone-bar">
            <SettingsAppSwitcher />
            <SettingsSubheaderBar />
          </header>
        ) : null}
        <TabPanel value={activeCategory} className={contentClassName}>
          {!settingsReady && settingsLoadError === null && <p role="status">{t("common.loading")}</p>}
          {settingsLoadError !== null && (
            <div role="alert">
              <p>{tf("settings.load.failed", { error: settingsLoadError })}</p>
              <Button onClick={retrySettingsLoad}>{t("common.retry")}</Button>
            </div>
          )}
          {settingsLoadError !== null && activeSettingsApp === "loom" && activeCategory === "network" && (
            <ConnectionModeSettingsPanel baseUrl={snapshot.baseUrl}
              beforeSave={controller.prepareConnectionSwitch} afterSave={controller.finishConnectionSwitch} />
          )}
          <fieldset
            className="settings-category-fieldset"
            disabled={locked}
            hidden={!settingsReady}
            style={{ border: 0, padding: 0, margin: 0, minWidth: 0 }}
          >
            {!settingsReady ? null : activeSettingsApp === "loom" ? (
              <LoomSettingsSections
                baseUrl={snapshot.baseUrl}
                online={online}
                controller={controller}
              />
            ) : activeCategory === "general" ? (
              <OtterGeneralSettingsPanel targetState={otterTargetState} baseUrl={snapshot.baseUrl} online={online} />
            ) : activeCategory === "shortcuts" ? (
              <OtterShortcutSettings controller={controller} targetState={otterTargetState} />
            ) : activeCategory === "interactions" ? (
              <OtterPinInteraction
                key={JSON.stringify([snapshot.baseUrl, pinTargetId, online])}
                baseUrl={snapshot.baseUrl} online={online} deviceId={pinTargetId}
              />
            ) : activeCategory === "cache" ? (
              <OtterCacheSettingsPanel
                settings={draft.hook_cache}
                snapshot={otterCacheSnapshot}
                loading={otterCacheLoading}
                busyKind={otterCacheBusyKind}
                onSettingsChange={updateOtterCacheDraft}
                onClear={(kind) => void clearOtterCache(kind)}
              />
            ) : activeCategory === "network" ? (
              <NetworkSettingsPanel
                appName="Otter"
                value={draft.network.hook}
                onChange={(patch) => updateNetworkDraft("hook", patch)}
              />
            ) : activeCategory === "about" ? (
              <AboutPanel
                app="hook"
                diagnostics={appDiagnostics.hook}
                logLevel={draft.system.hook_log_level}
                onLogLevelChange={(logLevel) =>
                  setDraft((current) => ({ ...current, system: { ...current.system, hook_log_level: logLevel } }))
                }
                onCheckUpdate={() => checkApplicationUpdate("hook")}
                onOpenLog={(target) => void openApplicationLog("hook", target)}
                onOpenRepository={(url) => void openRepository(url)}
              />
            ) : null}
          </fieldset>
        </TabPanel>
      </section>
      <ShortcutEditDialog controller={controller} onApplied={applyOtterShortcut} />
      <QuickBindingDialog controller={controller} />
    </>
  );
}
