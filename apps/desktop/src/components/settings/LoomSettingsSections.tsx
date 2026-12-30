// Renders the active Loom settings category panel without redundant inner category headers.
import { parsePersistedDisplayLanguage, setLanguage } from "../../i18n/index.ts";
import { AboutPanel } from "./AboutPanel";
import { ConnectionModeSettingsPanel } from "./ConnectionModeSettingsPanel";
import { McpShareSettingsPanel } from "./McpShareSettingsPanel";
import { OrchComputePanel } from "./orch/OrchComputePanel";
import { CapabilityExtensionsPanel } from "./capabilities/CapabilityExtensionsPanel";
import { AiModelSettingsPanel } from "./ai/AiModelSettingsPanel";
import {
  ArtStoreSettingsPanel,
  GeneralSettingsPanel,
  LoomCacheSettingsPanel,
  McpSettingsPanel,
  NetworkSettingsPanel,
} from "./SettingsPanels";
import type { useSettingsPanelController } from "./useSettingsPanelController";

export function LoomSettingsSections({
  baseUrl,
  online = true,
  controller,
}: {
  baseUrl: string;
  online?: boolean;
  controller: ReturnType<typeof useSettingsPanelController>;
}) {
  const {
    appDiagnostics,
    appPaths,
    artStoreTrustPolicy,
    artStoreTrustPolicyBusy,
    checkApplicationUpdate,
    clearLoomCache,
    draft,
    loomCacheBusyKind,
    loomCacheLoading,
    loomCacheSnapshot,
    openApplicationLog,
    openRepository,
    openSettingsSection,
    setDraft,
    toggleMinimizeToTray,
    updateArtStoreDraft,
    updateArtStoreTrustPolicy,
    updateLoomCacheDraft,
    updateMcpDraft,
    updateNetworkDraft,
  } = controller;

  const activeCategory = openSettingsSection ?? "general";

  if (activeCategory === "mcp") {
    return (
      <div className="settings-category-panel settings-category-panel--cards" id="mcp">
        <div className="settings-card-surface">
          <McpSettingsPanel value={draft.mcp} onChange={updateMcpDraft} />
        </div>
        <div className="settings-card-surface">
          <McpShareSettingsPanel baseUrl={baseUrl} online={online} />
        </div>
      </div>
    );
  }

  if (activeCategory === "art-store") {
    return (
      <div className="settings-category-panel" id="art-store">
        <ArtStoreSettingsPanel
          value={draft.art_store}
          trustPolicy={artStoreTrustPolicy}
          trustPolicyBusy={artStoreTrustPolicyBusy}
          onChange={updateArtStoreDraft}
          onTrustPolicyChange={(policy) => void updateArtStoreTrustPolicy(policy)}
        />
      </div>
    );
  }

  if (activeCategory === "capabilities") {
    return (
      <div className="settings-category-panel" id="capabilities" data-setting-id="loom-capabilities" tabIndex={-1}>
        <CapabilityExtensionsPanel baseUrl={baseUrl} online={online} onConfigureAi={() => controller.toggleSettingsSection("ai")} />
      </div>
    );
  }

  if (activeCategory === "ai") {
    return (
      <div className="settings-category-panel" id="ai" data-setting-id="loom-ai-models" tabIndex={-1}>
        <AiModelSettingsPanel key={baseUrl} baseUrl={baseUrl} online={online} />
      </div>
    );
  }

  if (activeCategory === "cache") {
    return (
      <div className="settings-category-panel" id="cache">
        <LoomCacheSettingsPanel
          settings={draft.loom_cache}
          snapshot={loomCacheSnapshot}
          loading={loomCacheLoading}
          busyKind={loomCacheBusyKind}
          onSettingsChange={updateLoomCacheDraft}
          onClear={(kind) => void clearLoomCache(kind)}
        />
      </div>
    );
  }

  if (activeCategory === "network") {
    return (
      <div className="settings-category-panel" id="network">
        <ConnectionModeSettingsPanel
          baseUrl={baseUrl}
          beforeSave={controller.prepareConnectionSwitch}
          afterSave={controller.finishConnectionSwitch}
        />
        <NetworkSettingsPanel
          appName="Loom"
          value={draft.network.loom}
          onChange={(patch) => updateNetworkDraft("loom", patch)}
        />
        <OrchComputePanel baseUrl={baseUrl} online={online && !controller.connectionSwitching} />
      </div>
    );
  }

  if (activeCategory === "about") {
    return (
      <div className="settings-category-panel" id="about">
        <AboutPanel
          app="loom"
          diagnostics={{
            ...appDiagnostics.loom,
            logDir: appDiagnostics.loom.logDir || appPaths?.logDir || "",
          }}
          logLevel={draft.system.loom_log_level}
          onLogLevelChange={(logLevel) =>
            setDraft((current) => ({
              ...current,
              system: { ...current.system, loom_log_level: logLevel },
            }))
          }
          onCheckUpdate={() => checkApplicationUpdate("loom")}
          onOpenLog={(target) => void openApplicationLog("loom", target)}
          onOpenRepository={(url) => void openRepository(url)}
        />
      </div>
    );
  }

  return (
    <div className="settings-category-panel" id="general">
      <GeneralSettingsPanel
        appName="loom"
        value={{
          language: draft.general.language,
          theme: draft.general.theme,
          closeToTray: draft.general.minimize_to_tray,
        }}
        onChange={(patch) => {
          if (patch.closeToTray !== undefined) {
            toggleMinimizeToTray(patch.closeToTray);
            return;
          }
          const nextLanguage =
            patch.language === undefined ? undefined : parsePersistedDisplayLanguage(patch.language);
          if (nextLanguage !== undefined) {
            setLanguage(nextLanguage);
          }
          setDraft((current) => ({
            ...current,
            general: {
              ...current.general,
              ...(nextLanguage === undefined ? {} : { language: nextLanguage }),
              ...(patch.theme === undefined ? {} : { theme: patch.theme }),
            },
          }));
        }}
      />
    </div>
  );
}
