import { Notice, Select, Tab, TabList, TabPanel, TabsRoot } from "@neuro/ui";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { useUiText } from "../../../i18n/index.ts";
import {
  type AiModelInventory,
  type AiSettings,
  type AiStatus,
  getAiModels,
  getAiStatus,
  modeFromDualRoutes,
  resolveDualRoutes,
  type RouteTarget,
  saveAiSettings,
  testAiChannel,
} from "../../../services/loomApi/aiModels";
import { errorMessage } from "../../../services/loomApi/transport";
import type { ImageChannel } from "../../../services/loomApi/aiImages";
import { getLoomConnectionProfile, isDesktopTauriShell } from "../../../services/loomRuntimeTarget";
import { pushAppToast } from "../../feedback/AppFeedback";
import { useSettingsNavigation } from "../SettingsNavigation";
import { AiGatewayForm } from "./AiGatewayForm";
import { AiImageForm } from "./AiImageForm";
import { LocalModelsForm } from "./LocalModelsForm";
import "./aiModels.css";

export type RunAiAction = (action: () => Promise<unknown>, successToast?: string) => Promise<void>;
type AiTab = "local" | "gateway" | "images";

const ALL_ROUTE_TARGETS: readonly RouteTarget[] = ["gateway1", "gateway2", "local_gguf"];

export function AiModelSettingsPanel({ baseUrl, online }: { baseUrl: string; online: boolean }) {
  const { t, tf } = useUiText();
  const [inventory, setInventory] = useState<AiModelInventory | null>(null);
  const [gateway, setGateway] = useState<AiStatus | null>(null);
  const [tab, setTab] = useState<AiTab>("local");
  const [gatewaySlot, setGatewaySlot] = useState<ImageChannel>("gateway1");
  const [readError, setReadError] = useState("");
  const [busy, setBusy] = useState(false);
  const [canOpenFolder, setCanOpenFolder] = useState(false);
  const tabInitialized = useRef(false);
  const executing = useRef(false);
  const query = useRef(0);
  const target = useSettingsNavigation()?.target;

  useEffect(() => {
    if (target?.id !== "loom-ai-images") return;
    tabInitialized.current = true;
    setTab("images");
  }, [target]);

  const updateView = async (mayApply: () => boolean = () => true) => {
    const revision = ++query.current;
    try {
      const [next, status] = await Promise.all([getAiModels(baseUrl), getAiStatus(baseUrl)]);
      if (revision !== query.current || !mayApply()) return;
      setInventory(next);
      setGateway(status);
      setReadError("");
      if (!tabInitialized.current) {
        tabInitialized.current = true;
        const { primary } = resolveDualRoutes(next, status);
        if (primary !== "local_gguf" && next.models.length === 0 && (status.configured || next.secondaryGateway?.configured)) {
          setTab("gateway");
        }
      }
    } catch (error) {
      if (revision === query.current && mayApply()) setReadError(errorMessage(error));
    }
  };

  const activeDownload = Boolean(
    inventory?.download &&
      ["downloading", "paused", "verifying", "installing", "cancelling"].includes(
        inventory.download.state,
      ),
  );

  useEffect(() => {
    if (!online) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const intervalMs = activeDownload ? 1000 : 2800;
    const poll = async () => {
      if (!executing.current) await updateView(() => active);
      if (active) timer = setTimeout(() => void poll(), intervalMs);
    };
    void poll();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [baseUrl, online, activeDownload]);

  useEffect(() => {
    if (!isDesktopTauriShell()) return;
    let active = true;
    void getLoomConnectionProfile()
      .then((profile) => {
        if (active) setCanOpenFolder(profile.mode === "local");
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [baseUrl]);

  const run: RunAiAction = async (action, successToast) => {
    if (executing.current || !online) return;
    executing.current = true;
    ++query.current;
    setBusy(true);
    try {
      await action();
      await updateView();
      if (successToast) pushAppToast({ level: "info", text: successToast });
    } catch (error) {
      pushAppToast({ level: "error", text: errorMessage(error) });
      await updateView();
    } finally {
      executing.current = false;
      setBusy(false);
    }
  };

  const save = async (settings: AiSettings) => {
    setInventory(await saveAiSettings(baseUrl, settings));
  };

  const testChannel = (channel: RouteTarget, model?: string) =>
    run(async () => {
      const result = await testAiChannel(baseUrl, channel, model);
      pushAppToast({ level: "info", text: tf("settings.ai.testPassed", { model: result.model }) });
    });

  const disabled = !online || busy || Boolean(readError);
  const dualRoutes = inventory && gateway ? resolveDualRoutes(inventory, gateway) : null;

  const targetLabel = (target: RouteTarget) => {
    if (target === "local_gguf") return t("settings.ai.target.localGguf");
    if (target === "gateway1") return t("settings.ai.target.gateway1");
    return t("settings.ai.target.gateway2");
  };

  const applyDualRoute = (nextPrimary: RouteTarget, nextFallback: RouteTarget | null) => {
    if (!inventory) return;
    const sanitizedFallback = nextFallback === nextPrimary ? null : nextFallback;
    const derivedMode = modeFromDualRoutes(nextPrimary, sanitizedFallback);
    void run(
      () =>
        save({
          ...inventory.settings,
          mode: derivedMode,
          primaryRoute: nextPrimary,
          fallbackRoute: sanitizedFallback,
        }),
      t("settings.ai.saved"),
    );
  };

  return (
    <TabsRoot asChild value={tab} onValueChange={(value) => setTab(value as AiTab)}>
      <section className="ai-model-settings" aria-label={t("settings.sections.ai")}
        data-setting-id="loom-ai-images" tabIndex={-1}>
        {!online ? <Notice tone="warning">{t("settings.ai.offline")}</Notice> : null}
        {readError ? <Notice tone="danger">{readError}</Notice> : null}

        {inventory && gateway && dualRoutes ? (
          <>
            <div className="ai-settings__toolbar">
              <TabList className="capability-settings__tabs" label={t("settings.sections.ai")}>
                <Tab value="local">
                  {inventory.models.length > 0
                    ? tf("settings.ai.tabLocalCount", { count: inventory.models.length })
                    : t("settings.ai.tabLocal")}
                </Tab>
                <Tab value="gateway">{t("settings.ai.tabGateway")}</Tab>
                <Tab value="images">{t("settings.images.tab")}</Tab>
              </TabList>

              <div className="ai-dual-route-bar" hidden={tab === "images"}>
                <label className="ai-settings__route-inline">
                  <span>{t("settings.ai.primaryRoute")}</span>
                  <Select
                    className="ai-settings__route-select"
                    aria-label={t("settings.ai.primaryRoute")}
                    value={dualRoutes.primary}
                    disabled={disabled}
                    onChange={(event) => {
                      const nextPrimary = event.currentTarget.value as RouteTarget;
                      const nextFallback =
                        dualRoutes.fallback === nextPrimary ? null : dualRoutes.fallback;
                      applyDualRoute(nextPrimary, nextFallback);
                    }}
                  >
                    {ALL_ROUTE_TARGETS.map((target) => (
                      <option key={target} value={target}>
                        {targetLabel(target)}
                      </option>
                    ))}
                  </Select>
                </label>

                <span className="ai-dual-route__arrow" aria-hidden="true">
                  →
                </span>

                <label className="ai-settings__route-inline">
                  <span>{t("settings.ai.fallbackRoute")}</span>
                  <Select
                    className="ai-settings__route-select"
                    aria-label={t("settings.ai.fallbackRoute")}
                    value={dualRoutes.fallback ?? "none"}
                    disabled={disabled}
                    onChange={(event) => {
                      const raw = event.currentTarget.value;
                      applyDualRoute(
                        dualRoutes.primary,
                        raw === "none" ? null : (raw as RouteTarget),
                      );
                    }}
                  >
                    <option value="none">{t("settings.ai.fallbackNone")}</option>
                    {ALL_ROUTE_TARGETS.filter((target) => target !== dualRoutes.primary).map(
                      (target) => (
                        <option key={target} value={target}>
                          {targetLabel(target)}
                        </option>
                      ),
                    )}
                  </Select>
                </label>
              </div>
            </div>

            <TabPanel value="local">
              <LocalModelsForm
                baseUrl={baseUrl}
                inventory={inventory}
                disabled={disabled}
                run={run}
                save={save}
                openFolder={
                  canOpenFolder ? () => run(() => invoke("open_loom_models_folder")) : undefined
                }
              />
            </TabPanel>

            <TabPanel value="gateway">
              <AiGatewayForm
                baseUrl={baseUrl}
                slot={gatewaySlot}
                setSlot={setGatewaySlot}
                gateway1={gateway}
                inventory={inventory}
                disabled={disabled}
                run={run}
                saveSettings={save}
                setInventory={setInventory}
                testChannel={testChannel}
              />
            </TabPanel>

            <TabPanel value="images">
              {tab === "images" && online && !busy ? (
                <AiImageForm
                  key={JSON.stringify([gateway.base_url, gateway.has_token, inventory.secondaryGateway?.base_url,
                    inventory.secondaryGateway?.has_token, inventory.settings.mode])}
                  baseUrl={baseUrl}
                  gateways={{ gateway1: gateway, gateway2: inventory.secondaryGateway }}
                  configure={(channel) => {
                    setGatewaySlot(channel);
                    setTab("gateway");
                  }}
                />
              ) : null}
            </TabPanel>
          </>
        ) : null}
      </section>
    </TabsRoot>
  );
}
