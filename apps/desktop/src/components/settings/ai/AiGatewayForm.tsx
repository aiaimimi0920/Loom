import { Badge, Button, Input } from "@neuro/ui";
import { useEffect, useMemo, useState } from "react";
import { useUiText } from "../../../i18n/index.ts";
import {
  type AiModelInventory,
  type AiSettings,
  type AiStatus,
  fetchGatewayRemoteModels,
  normalizeGatewayOriginInput,
  type RouteTarget,
  saveAiGateway,
  saveSecondaryGateway,
  shortGatewayHost,
  syncSecondaryGatewayModels,
} from "../../../services/loomApi/aiModels";
import { pushAppToast } from "../../feedback/AppFeedback";
import type { RunAiAction } from "./AiModelSettingsPanel";

type ChannelSlot = "gateway1" | "gateway2";

export function AiGatewayForm({
  baseUrl,
  slot,
  setSlot,
  gateway1,
  inventory,
  disabled,
  run,
  saveSettings,
  setInventory,
  testChannel,
}: {
  baseUrl: string;
  slot: ChannelSlot;
  setSlot: (channel: ChannelSlot) => void;
  gateway1: AiStatus;
  inventory: AiModelInventory;
  disabled: boolean;
  run: RunAiAction;
  saveSettings: (settings: AiSettings) => Promise<void>;
  setInventory: (next: AiModelInventory) => void;
  testChannel: (channel: RouteTarget, model?: string) => Promise<void>;
}) {
  const { t, tf } = useUiText();

  const gateway2: AiStatus = inventory.secondaryGateway ?? {
    configured: false,
    has_token: false,
  };
  const activeStatus = slot === "gateway1" ? gateway1 : gateway2;

  const [origin, setOrigin] = useState(activeStatus.base_url ?? "");
  const [model, setModel] = useState(activeStatus.model ?? "");
  const [token, setToken] = useState("");
  const [newModel, setNewModel] = useState("");
  const [modelFilter, setModelFilter] = useState("");

  useEffect(() => {
    setOrigin(activeStatus.base_url ?? "");
    setModel(activeStatus.model ?? "");
    setToken("");
    setNewModel("");
    setModelFilter("");
  }, [slot, activeStatus.base_url, activeStatus.model]);

  const normalizedOrigin = normalizeGatewayOriginInput(origin);
  const valid = normalizedOrigin !== null;

  const storedModels =
    slot === "gateway1"
      ? (inventory.settings.gatewayModels ?? [])
      : (inventory.settings.secondaryGatewayModels ?? []);

  const registeredModels = useMemo(() => {
    const set = new Set<string>();
    if (activeStatus.model?.trim()) set.add(activeStatus.model.trim());
    for (const entry of storedModels) {
      if (entry.trim()) set.add(entry.trim());
    }
    return [...set];
  }, [activeStatus.model, storedModels]);

  const filteredModels = useMemo(() => {
    const query = modelFilter.trim().toLowerCase();
    const matched = query
      ? registeredModels.filter((item) => item.toLowerCase().includes(query))
      : registeredModels;
    return matched.slice(0, 200);
  }, [modelFilter, registeredModels]);

  const saveModelList = (list: string[]) =>
    saveSettings(
      slot === "gateway1"
        ? { ...inventory.settings, gatewayModels: list }
        : { ...inventory.settings, secondaryGatewayModels: list },
    );

  const persistChannel = (nextDefault: string, clearKey = false) =>
    run(async () => {
      if (!normalizedOrigin) return;
      const trimmedModel = nextDefault.trim();
      if (slot === "gateway1") {
        let chosenModel = trimmedModel;
        let discovered: string[] = [];
        if (!chosenModel) {
          discovered = await fetchGatewayRemoteModels(baseUrl, {
            gatewayOrigin: normalizedOrigin,
            authToken: token.trim() || undefined,
          }).catch(() => []);
          chosenModel = discovered[0] ?? "";
        }
        await saveAiGateway(baseUrl, {
          enabled: true,
          baseUrl: normalizedOrigin,
          ...(chosenModel ? { defaultModel: chosenModel } : {}),
          ...(token.trim() && !clearKey ? { authToken: token.trim() } : {}),
          ...(clearKey ? { clearAuthToken: true } : {}),
          timeoutSeconds: activeStatus.timeout_seconds,
        });
        const merged = [
          ...new Set([
            ...storedModels,
            ...(chosenModel ? [chosenModel] : []),
            ...discovered,
          ]),
        ].slice(0, 1024);
        if (merged.length !== storedModels.length) {
          await saveModelList(merged);
        }
        if (chosenModel) setModel(chosenModel);
      } else {
        const updated = await saveSecondaryGateway(baseUrl, {
          enabled: true,
          baseUrl: normalizedOrigin,
          ...(trimmedModel ? { defaultModel: trimmedModel } : {}),
          ...(token.trim() && !clearKey ? { authToken: token.trim() } : {}),
          ...(clearKey ? { clearAuthToken: true } : {}),
          timeoutSeconds: activeStatus.timeout_seconds,
        });
        setInventory(updated);
      }
      setOrigin(normalizedOrigin);
      setToken("");
    }, t(clearKey ? "settings.ai.keyCleared" : "settings.ai.saved"));

  const handleSyncRemoteModels = () =>
    run(async () => {
      if (!normalizedOrigin) return;
      if (slot === "gateway1") {
        const remote = await fetchGatewayRemoteModels(baseUrl, {
          gatewayOrigin: normalizedOrigin,
          authToken: token.trim() || undefined,
        });
        const merged = [...new Set([...registeredModels, ...remote])].slice(0, 1024);
        const chosenDefault = model.trim() || remote[0] || merged[0] || "";
        await saveAiGateway(baseUrl, {
          enabled: true,
          baseUrl: normalizedOrigin,
          ...(chosenDefault ? { defaultModel: chosenDefault } : {}),
          ...(token.trim() ? { authToken: token.trim() } : {}),
          timeoutSeconds: activeStatus.timeout_seconds,
        });
        await saveModelList(merged);
        setOrigin(normalizedOrigin);
        if (chosenDefault) setModel(chosenDefault);
        setToken("");
        pushAppToast({
          level: "info",
          text: tf("settings.ai.syncedCount", { count: remote.length }),
        });
      } else {
        const res = await syncSecondaryGatewayModels(baseUrl, {
          baseUrl: normalizedOrigin,
          ...(token.trim() ? { authToken: token.trim() } : {}),
        });
        setInventory(res.inventory);
        setOrigin(normalizedOrigin);
        setToken("");
        pushAppToast({
          level: "info",
          text: tf("settings.ai.syncedCount", { count: res.models.length }),
        });
      }
    });

  const handleClearSecondary = () =>
    run(async () => {
      const updated = await saveSecondaryGateway(baseUrl, {
        enabled: false,
        baseUrl: "",
        clearAuthToken: true,
      });
      setInventory(updated);
      setOrigin("");
      setModel("");
      setToken("");
    }, t("settings.ai.channelCleared"));

  const handleAddModel = () => {
    const candidate = newModel.trim();
    if (!candidate) return;
    const nextList = [...new Set([...registeredModels, candidate])].slice(0, 1024);
    setNewModel("");
    void run(async () => {
      await saveModelList(nextList);
      if (!activeStatus.model && normalizedOrigin) {
        setModel(candidate);
        const payload = {
          enabled: true,
          baseUrl: normalizedOrigin,
          defaultModel: candidate,
          timeoutSeconds: activeStatus.timeout_seconds,
        };
        if (slot === "gateway1") {
          await saveAiGateway(baseUrl, payload);
        } else {
          setInventory(await saveSecondaryGateway(baseUrl, payload));
        }
      }
    }, t("settings.ai.saved"));
  };

  const handleRemoveModel = (target: string) => {
    const remaining = registeredModels.filter((item) => item !== target);
    void run(async () => {
      await saveModelList(remaining);
      if (activeStatus.model === target && activeStatus.configured && activeStatus.base_url) {
        const fallback = remaining[0] ?? "";
        setModel(fallback);
        const saveFn = slot === "gateway1" ? saveAiGateway : saveSecondaryGateway;
        await saveFn(baseUrl, {
          enabled: true,
          baseUrl: activeStatus.base_url,
          ...(fallback ? { defaultModel: fallback } : {}),
          timeoutSeconds: activeStatus.timeout_seconds,
        });
      }
    });
  };

  const channelSummary = (st: AiStatus) =>
    st.configured && st.base_url
      ? shortGatewayHost(st.base_url)
      : t("settings.ai.channelUnconfigured");

  return (
    <div className="ai-gateway-panel">
      <div className="ai-channel-bar" role="group" aria-label={t("settings.ai.tabGateway")}>
        <div className="ai-channel-bar__pills">
          <Button
            compact
            variant={slot === "gateway1" ? "secondary" : "quiet"}
            className="ai-channel-pill"
            data-active={slot === "gateway1"}
            onClick={() => setSlot("gateway1")}
          >
            <span
              className="ai-status-dot"
              data-state={gateway1.configured ? "running" : "stopped"}
              aria-hidden="true"
            />
            <span>{t("settings.ai.channel1Title")}</span>
            <small>{channelSummary(gateway1)}</small>
          </Button>
          <Button
            compact
            variant={slot === "gateway2" ? "secondary" : "quiet"}
            className="ai-channel-pill"
            data-active={slot === "gateway2"}
            onClick={() => setSlot("gateway2")}
          >
            <span
              className="ai-status-dot"
              data-state={gateway2.configured ? "running" : "stopped"}
              aria-hidden="true"
            />
            <span>{t("settings.ai.channel2Title")}</span>
            <small>{channelSummary(gateway2)}</small>
          </Button>
        </div>
        {slot === "gateway2" && (gateway2.configured || gateway2.has_token) ? (
          <Button
            compact
            variant="quiet"
            className="ai-danger-quiet"
            disabled={disabled}
            onClick={() => void handleClearSecondary()}
          >
            {t("settings.ai.disableChannel")}
          </Button>
        ) : null}
      </div>

      <form
        className="ai-gateway-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (!valid || disabled) return;
          void persistChannel(model, false);
        }}
      >
        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{t("settings.ai.gatewayOrigin")}</strong>
            <span>{t("settings.ai.originHint")}</span>
          </div>
          <Input
            className="settings-network-row__control"
            aria-label={t("settings.ai.gatewayOrigin")}
            value={origin}
            required
            maxLength={512}
            placeholder="http://127.0.0.1:4200 / https://api.openai.com"
            aria-invalid={Boolean(origin.trim() && !valid)}
            onChange={(event) => setOrigin(event.currentTarget.value)}
          />
        </div>

        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{t("settings.ai.apiKey")}</strong>
            <span>{t("settings.images.bearerHint")}</span>
          </div>
          <div className="ai-inline-field-actions">
            <Input
              className="ai-gateway-input"
              aria-label={t("settings.ai.apiKey")}
              type="password"
              autoComplete="new-password"
              value={token}
              maxLength={4096}
              placeholder={t(activeStatus.has_token ? "settings.ai.keySaved" : "settings.ai.optional")}
              onChange={(event) => setToken(event.currentTarget.value)}
            />
            {activeStatus.has_token ? (
              <Button
                compact
                variant="quiet"
                type="button"
                className="ai-danger-quiet"
                disabled={disabled || !valid}
                onClick={() => void persistChannel(model, true)}
              >
                {t("settings.ai.keyClear")}
              </Button>
            ) : null}
          </div>
        </div>

        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{t("settings.ai.modelName")}</strong>
          </div>
          <div className="ai-inline-field-actions">
            <Input
              className="ai-gateway-input"
              aria-label={t("settings.ai.modelName")}
              value={model}
              maxLength={256}
              placeholder={t("settings.ai.modelOptionalPlaceholder")}
              onChange={(event) => setModel(event.currentTarget.value)}
            />
            <Button compact variant="primary" type="submit" disabled={disabled || !valid}>
              {t("settings.ai.save")}
            </Button>
            <Button
              compact
              variant="quiet"
              type="button"
              disabled={disabled || !valid}
              onClick={() => void handleSyncRemoteModels()}
            >
              {t("settings.ai.syncGatewayModels")}
            </Button>
            <Button
              compact
              variant="quiet"
              type="button"
              disabled={disabled || !activeStatus.configured || !activeStatus.model}
              onClick={() => void testChannel(slot)}
            >
              {t("settings.ai.test")}
            </Button>
          </div>
        </div>
      </form>

      <div className="ai-section">
        <div className="ai-catalog__header">
          <h4>
            {t("settings.ai.gatewayModelsTitle")} ({registeredModels.length})
          </h4>
          <div className="ai-inline-field-actions">
            {registeredModels.length > 8 ? (
              <Input
                className="ai-catalog__search"
                value={modelFilter}
                maxLength={128}
                placeholder={t("settings.ai.searchPlaceholder")}
                aria-label={t("settings.ai.searchPlaceholder")}
                onChange={(event) => setModelFilter(event.currentTarget.value)}
              />
            ) : null}
            <Input
              className="ai-catalog__search"
              value={newModel}
              maxLength={256}
              placeholder={t("settings.ai.addModelPlaceholder")}
              aria-label={t("settings.ai.addModelPlaceholder")}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  handleAddModel();
                }
              }}
              onChange={(event) => setNewModel(event.currentTarget.value)}
            />
            <Button compact disabled={disabled || !newModel.trim()} onClick={handleAddModel}>
              {t("settings.ai.addModelAction")}
            </Button>
          </div>
        </div>

        {registeredModels.length > 0 ? (
          filteredModels.length > 0 ? (
            <div className="ai-installed-list ai-installed-list--scroll">
              {filteredModels.map((item) => {
              const isDefault = activeStatus.model === item;
              return (
                <div className="ai-installed-row" key={item} data-default={isDefault}>
                  <div className="ai-installed-row__main">
                    <strong>{item}</strong>
                    {isDefault ? <Badge tone="success">{t("settings.ai.defaultBadge")}</Badge> : null}
                  </div>
                  <div className="ai-installed-row__actions">
                    {!isDefault && activeStatus.configured ? (
                      <Button
                        compact
                        variant="quiet"
                        disabled={disabled || !valid}
                        onClick={() => {
                          setModel(item);
                          void persistChannel(item, false);
                        }}
                      >
                        {t("settings.ai.setDefault")}
                      </Button>
                    ) : null}
                    {activeStatus.configured ? (
                      <Button
                        compact
                        variant="quiet"
                        disabled={disabled}
                        onClick={() => void testChannel(slot, item)}
                      >
                        {t("settings.ai.test")}
                      </Button>
                    ) : null}
                    <Button
                      compact
                      variant="quiet"
                      className="ai-danger-quiet"
                      disabled={disabled || (isDefault && registeredModels.length === 1)}
                      onClick={() => handleRemoveModel(item)}
                    >
                      {t("settings.ai.removeAction")}
                    </Button>
                  </div>
                </div>
              );
              })}
            </div>
          ) : (
            <p className="ai-section__empty-inline">{t("settings.ai.noCatalogMatch")}</p>
          )
        ) : (
          <p className="ai-section__empty-inline">{t("settings.ai.gatewayModelsEmpty")}</p>
        )}
      </div>
    </div>
  );
}
