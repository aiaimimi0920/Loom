import { Badge, Button, Input, MultiSelect, Notice, Select } from "@neuro/ui";
import { useEffect, useMemo, useState } from "react";
import { useUiText } from "../../../i18n/index.ts";
import type { ImageChannel } from "../../../services/loomApi/aiImages";
import {
  type AiModelInventory, type AiSettings, type AiStatus, type RouteTarget,
  fetchGatewayRemoteModels, normalizeGatewayOriginInput, saveAiGateway, saveSecondaryGateway,
  shortGatewayHost, syncSecondaryGatewayModels,
} from "../../../services/loomApi/aiModels";
import { pushAppToast } from "../../feedback/AppFeedback";
import { AiGatewayModelList } from "./AiGatewayModelList";
import type { RunAiAction } from "./AiModelSettingsPanel";
import type { useGatewayImageGrant } from "./useGatewayImageGrant";
import "./aiGateway.css";

interface Props {
  baseUrl: string;
  slot: ImageChannel;
  setSlot: (channel: ImageChannel) => void;
  gateway1: AiStatus;
  inventory: AiModelInventory;
  image: ReturnType<typeof useGatewayImageGrant>;
  disabled: boolean;
  run: RunAiAction;
  saveSettings: (settings: AiSettings) => Promise<void>;
  setInventory: (next: AiModelInventory) => void;
  testChannel: (channel: RouteTarget, model?: string) => Promise<void>;
}

export function AiGatewayForm({
  baseUrl, slot, setSlot, gateway1, inventory, image, disabled: busy, run, saveSettings, setInventory, testChannel,
}: Props) {
  const { t, tf } = useUiText();
  const gateway2: AiStatus = inventory.secondaryGateway ?? { configured: false, has_token: false };
  const channels = { gateway1, gateway2 };
  const active = channels[slot];
  const [origin, setOrigin] = useState(active.base_url ?? "");
  const [model, setModel] = useState(active.model ?? "");
  const [token, setToken] = useState("");
  useEffect(() => {
    setOrigin(active.base_url ?? "");
    setModel(active.model ?? "");
    setToken("");
  }, [slot, active.base_url, active.model]);

  const normalized = normalizeGatewayOriginInput(origin);
  const disabled = busy || image.loading;
  const { config, draft, validPolish, owns, synchronize } = image;
  const otherSlot = slot === "gateway1" ? "gateway2" : "gateway1";
  const otherOwns = config?.granted && config.channel === otherSlot;
  const devices = config?.devices ?? [];
  const stored = slot === "gateway1" ? inventory.settings.gatewayModels : inventory.settings.secondaryGatewayModels;
  const registered = useMemo(() => [...new Set([active.model, ...(stored ?? [])]
    .map((id) => id?.trim() ?? "").filter(Boolean))], [active.model, stored]);
  const saveList = (list: string[]) => saveSettings({
    ...inventory.settings,
    [slot === "gateway1" ? "gatewayModels" : "secondaryGatewayModels"]: list,
  });

  async function writeChannel(nextModel: string, clearKey = false, fetched?: string[]) {
    if (!normalized) return;
    let chosen = nextModel.trim();
    const authToken = clearKey ? undefined : token.trim() || undefined;
    // Primary supports an optional default. Discovery is best effort only for an empty default.
    if (slot === "gateway1" && !chosen && !clearKey && fetched === undefined) {
      const discovered = await fetchGatewayRemoteModels(baseUrl, { gatewayOrigin: normalized, authToken }).catch(() => []);
      chosen = discovered[0] ?? "";
    }
    const update = {
      enabled: true, baseUrl: normalized, defaultModel: chosen || undefined, authToken,
      clearAuthToken: clearKey || undefined, timeoutSeconds: active.timeout_seconds,
    };
    if (slot === "gateway1") {
      await saveAiGateway(baseUrl, update);
      const models = fetched !== undefined ? [...fetched, chosen, draft.model] : [...(stored ?? []), chosen];
      const merged = [...new Set(models.filter(Boolean))].slice(0, 1024);
      if (merged.length !== (stored?.length ?? 0) || merged.some((id, idx) => id !== stored?.[idx])) {
        await saveList(merged);
      }
    } else {
      // The secondary writer persists its discovered/default models along with the channel.
      setInventory(await saveSecondaryGateway(baseUrl, update));
    }
    setOrigin(normalized);
    setToken("");
    if (chosen) setModel(chosen);
  }

  const persistChannel = (imageModel: string) => {
    if (disabled || !normalized || !validPolish) return;
    void run(async () => {
      await writeChannel(model);
      if (imageModel || owns || config?.origins[slot] !== normalized) {
        await synchronize("save", normalized, imageModel);
      }
    }, t("settings.ai.saved"));
  };

  const fetchModels = () => run(async () => {
    if (!normalized) return;
    const authToken = token.trim() || undefined;
    let count: number;
    if (slot === "gateway1") {
      const remote = await fetchGatewayRemoteModels(baseUrl, { gatewayOrigin: normalized, authToken });
      await writeChannel(model.trim() || remote[0] || registered[0] || "", false, remote);
      count = remote.length;
    } else {
      const result = await syncSecondaryGatewayModels(baseUrl, { baseUrl: normalized, authToken });
      setInventory(result.inventory);
      setOrigin(normalized);
      setToken("");
      count = result.models.length;
    }
    await synchronize("refresh");
    pushAppToast({ level: "info", text: tf("settings.ai.syncedCount", { count }) });
  });

  const clearSecondary = () => run(async () => {
    setInventory(await saveSecondaryGateway(baseUrl, { enabled: false, baseUrl: "", clearAuthToken: true }));
    setOrigin("");
    setModel("");
    setToken("");
    image.selectModel("");
    await synchronize("revoke");
  }, t("settings.ai.channelCleared"));

  const addModel = (item: string) => run(async () => {
    await saveList([...registered, item]);
    if (!active.model && normalized) {
      const update = { enabled: true, baseUrl: normalized, defaultModel: item, timeoutSeconds: active.timeout_seconds };
      if (slot === "gateway1") await saveAiGateway(baseUrl, update);
      else setInventory(await saveSecondaryGateway(baseUrl, update));
      await synchronize("refresh");
    }
  }, t("settings.ai.saved"));

  const removeModel = (item: string) => run(async () => {
    const remaining = registered.filter((id) => id !== item);
    await saveList(remaining);
    if (item === active.model && active.configured && active.base_url) {
      const update = { enabled: true, baseUrl: active.base_url, defaultModel: remaining[0], timeoutSeconds: active.timeout_seconds };
      if (slot === "gateway1") await saveAiGateway(baseUrl, update);
      else setInventory(await saveSecondaryGateway(baseUrl, update));
    }
    if (draft.model === item) image.selectModel("");
    if (owns && config?.model === item) await synchronize("revoke");
  });

  return (
    <div className="ai-gateway-panel">
      <form className="ai-gateway-form" onSubmit={(event) => {
        event.preventDefault();
        persistChannel(draft.model);
      }}>
        <div className="ai-channel-bar" role="group" aria-label={t("settings.ai.tabGateway")}>
          <div className="ai-channel-bar__pills">
            {(["gateway1", "gateway2"] as const).map((channel) => {
              const status = channels[channel];
              const selected = channel === slot;
              return (
                <Button key={channel} compact type="button" className="ai-channel-pill"
                  variant={selected ? "secondary" : "quiet"} data-channel={channel} data-active={selected}
                  aria-pressed={selected} disabled={disabled} onClick={() => setSlot(channel)}>
                  <span className="ai-status-dot" data-state={status.configured ? "running" : "stopped"} aria-hidden="true" />
                  <span>{t(`settings.ai.target.${channel}`)}</span>
                  <small>{status.configured && status.base_url ? shortGatewayHost(status.base_url)
                    : t("settings.ai.channelUnconfigured")}</small>
                  {(selected ? draft.model : otherOwns) ? <Badge tone="info">{t("settings.images.badge")}</Badge> : null}
                </Button>
              );
            })}
          </div>
          <div className="ai-channel-bar__actions">
            {slot === "gateway2" && (gateway2.configured || gateway2.has_token) ? (
              <Button compact type="button" variant="quiet" className="ai-danger-quiet" disabled={disabled}
                onClick={clearSecondary}>{t("settings.ai.disableChannel")}</Button>
            ) : null}
            <Button compact type="button" variant="secondary" disabled={disabled || !normalized}
              onClick={fetchModels}>{t("settings.ai.syncGatewayModels")}</Button>
            <Button compact type="button" variant="quiet" disabled={disabled || !active.configured || !active.model}
              onClick={() => testChannel(slot)}>{t("settings.ai.test")}</Button>
            <Button compact type="submit" variant="primary" disabled={disabled || !normalized || !validPolish}>
              {t("settings.ai.save")}
            </Button>
          </div>
        </div>
        {image.error ? (
          <Notice role="alert" tone="danger">
            {t(image.error)}
            {!config ? <Button compact type="button" variant="quiet" disabled={disabled}
              onClick={image.reload}>{t("settings.images.reload")}</Button> : null}
          </Notice>
        )
          : owns && config?.reason ? <Notice tone="warning">{t(`settings.images.${config.reason}`)}</Notice> : null}
        <div className="settings-network-row">
          <strong>{t("settings.ai.gatewayOrigin")}</strong>
          <Input aria-label={t("settings.ai.gatewayOrigin")} value={origin} required maxLength={512}
            placeholder="http://127.0.0.1:4200 / https://..." disabled={disabled}
            aria-invalid={Boolean(origin.trim() && !normalized)} onChange={(event) => setOrigin(event.currentTarget.value)} />
        </div>
        <div className="settings-network-row">
          <strong>{t("settings.ai.apiKey")}</strong>
          <div className="ai-inline-field-actions">
            <Input aria-label={t("settings.ai.apiKey")} type="password" autoComplete="new-password" value={token}
              disabled={disabled} maxLength={4096} placeholder={t(active.has_token ? "settings.ai.keySaved" : "settings.ai.optional")}
              onChange={(event) => setToken(event.currentTarget.value)} />
            {active.has_token ? (
              <Button compact type="button" variant="quiet" className="ai-danger-quiet" disabled={disabled || !normalized}
                onClick={() => run(async () => {
                  await writeChannel(model, true);
                  await synchronize("refresh");
                }, t("settings.ai.keyCleared"))}>{t("settings.ai.keyClear")}</Button>
            ) : null}
          </div>
        </div>
        <div className="settings-network-row">
          <strong>{t("settings.ai.modelName")}</strong>
          <Input aria-label={t("settings.ai.modelName")} value={model} maxLength={256} disabled={disabled}
            placeholder={t("settings.ai.modelOptionalPlaceholder")} onChange={(event) => setModel(event.currentTarget.value)} />
        </div>
        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{t("settings.images.model")}</strong>
            {otherOwns ? <small className="ai-muted-note">{tf("settings.images.activeOnOtherSlot", {
              channel: t(`settings.ai.target.${otherSlot}`),
            })}</small> : null}
          </div>
          <div className="ai-inline-field-actions">
            <Select aria-label={t("settings.images.model")} disabled={disabled || !config} value={draft.model}
              onChange={(event) => image.selectModel(event.currentTarget.value)}>
              <option value="">{t(registered.length ? "settings.images.disabledSelectToEnable"
                : "settings.images.disabledFetchFirst")}</option>
              {[...new Set([draft.model, ...registered])].filter(Boolean).map((id) => <option key={id} value={id}>{id}</option>)}
            </Select>
            {draft.model || owns ? (
              <Button compact type="button" variant="quiet" className="ai-danger-quiet" disabled={disabled}
                onClick={() => {
                  image.selectModel("");
                  if (owns) void run(() => synchronize("revoke"));
                }}>{t("settings.images.disableAction")}</Button>
            ) : null}
          </div>
        </div>
        {draft.model ? (
          <div className="settings-network-row">
            <strong>{t("settings.images.polishModel")}</strong>
            <div>
              <Input aria-label={t("settings.images.polishModel")} value={draft.polishModel} maxLength={256}
                disabled={disabled} placeholder={t("settings.images.polishPlaceholder")} aria-invalid={!validPolish}
                onChange={(event) => image.setPolish(event.currentTarget.value)} />
              {!validPolish ? <small className="n-field-error">{t("settings.images.invalidPolishModel")}</small> : null}
            </div>
          </div>
        ) : null}
        {draft.model && devices.length ? (
          <div className="settings-network-row">
            <MultiSelect compact label={t("settings.images.devices")} values={image.devicesFor(normalized)}
              disabled={disabled || !normalized} formatSummary={(count) => tf("settings.images.deviceCount", { count })}
              options={devices.map(({ name, deviceId }) => ({ value: deviceId, label: name ? `${name} · ${deviceId}` : deviceId }))}
              onValuesChange={(ids) => { if (normalized) image.selectDevices(normalized, ids); }} />
          </div>
        ) : null}
      </form>
      <AiGatewayModelList key={slot} models={registered} defaultModel={active.model} imageModel={draft.model}
        configured={active.configured} disabled={disabled} canSetImage={Boolean(config && validPolish)}
        canSetDefault={Boolean(normalized)} onAdd={addModel} onDelete={removeModel}
        onTest={(item) => testChannel(slot, item)}
        onDefault={(item) => run(async () => {
          await writeChannel(item);
          await synchronize("refresh");
        }, t("settings.ai.saved"))}
        onImage={(item) => {
          image.selectModel(item);
          persistChannel(item);
        }} />
    </div>
  );
}
