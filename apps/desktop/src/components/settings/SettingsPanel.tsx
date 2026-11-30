// Coordinates Gateway-style single-panel settings workspace; persistence and shortcut semantics remain in the controller.
import { useEffect } from "react";
import { TabPanel, TabsRoot } from "@neuro/ui";
import { LOOM_TRAY_LANGUAGE_DOM_EVENT } from "../../hooks/useDesktopTrayEvents";
import { parsePersistedDisplayLanguage, useUiText } from "../../i18n/index.ts";
import { LoomSnapshot } from "../../services/loomApi";
import { AboutPanel } from "./AboutPanel";
import { GeneralSettingsPanel, NetworkSettingsPanel, OtterCacheSettingsPanel } from "./SettingsPanels";
import { LoomSettingsSections } from "./LoomSettingsSections";
import { OtterLanguageSettings } from "./OtterLanguageSettings";
import { OtterShortcutSettings } from "./OtterShortcutSettings";
import { OtterBuiltinShortcutSettings } from "./OtterBuiltinShortcutSettings";
import { SettingsCategoryTabs, SettingsAppSwitcher, useSettingsNavigation } from "./SettingsNavigation";
import { QuickBindingDialog, ShortcutEditDialog } from "./SettingsShortcutDialogs";
import type { SettingsSectionId } from "./settingsModel";
import { useSettingsPanelController } from "./useSettingsPanelController";

export function SettingsPanel({ snapshot }: { snapshot: LoomSnapshot }) {
  const { t } = useUiText();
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
    settingsLoading,
    setDraft,
    toggleSettingsSection,
    updateNetworkDraft,
    updateOtterCacheDraft,
    updateOtterGeneralDraft,
  } = controller;

  const locked = connectionSwitching || settingsLoading;
  const setNavigationLocked = navigation?.setLocked;

  useEffect(() => {
    setNavigationLocked?.(locked);
    return () => setNavigationLocked?.(false);
  }, [locked, setNavigationLocked]);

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
  const isFlatStage = activeSettingsApp === "loom" && activeCategory === "capabilities";
  const workspaceClassName = isFlatStage
    ? "settings-page settings-workspace settings-workspace--wide"
    : "settings-page settings-workspace";
  const contentClassName = isFlatStage
    ? "settings-workspace__content settings-workspace__content--flat"
    : "settings-workspace__content";

  const workspaceBody = (
    <section className={workspaceClassName} aria-label={t("settings.page.title")}>
      {!navigation ? (
        <header className="settings-workspace__standalone-bar">
          <SettingsAppSwitcher />
          <SettingsCategoryTabs />
        </header>
      ) : null}
      <TabPanel value={activeCategory} className={contentClassName}>
        <fieldset
          className="settings-category-fieldset"
          disabled={locked}
          style={{ border: 0, padding: 0, margin: 0, minWidth: 0 }}
        >
          {activeSettingsApp === "loom" ? (
            <LoomSettingsSections
              baseUrl={snapshot.baseUrl}
              online={snapshot.connectionState === "online"}
              controller={controller}
            />
          ) : activeCategory === "general" ? (
            <>
              <GeneralSettingsPanel
                appName="hook"
                value={{ theme: draft.hook_general.theme, closeToTray: draft.hook_general.close_to_tray }}
                onChange={updateOtterGeneralDraft}
              />
              <OtterLanguageSettings baseUrl={snapshot.baseUrl} online={snapshot.connectionState === "online"}
                active={activeSettingsApp === "hook" && activeCategory === "general"} />
            </>
          ) : activeCategory === "shortcuts" ? (
            <>
              <OtterBuiltinShortcutSettings key={snapshot.baseUrl} baseUrl={snapshot.baseUrl} online={snapshot.connectionState === "online"} />
              <OtterShortcutSettings controller={controller} />
            </>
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
      <ShortcutEditDialog controller={controller} />
      <QuickBindingDialog controller={controller} />
    </section>
  );

  if (navigation) {
    return workspaceBody;
  }

  return (
    <TabsRoot
      className="loom-settings-navigation-root"
      value={activeCategory}
      onValueChange={(next) => {
        if (!locked) toggleSettingsSection(next as SettingsSectionId);
      }}
    >
      {workspaceBody}
    </TabsRoot>
  );
}
