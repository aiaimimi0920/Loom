import { Badge, Button, Checkbox, Input, MultiSelect, Notice, Select } from "@neuro/ui";
import { useUiText } from "../../../i18n/index.ts";
import { imageOperations, type ImageChannel } from "../../../services/loomApi/aiImages";
import type { AiStatus } from "../../../services/loomApi/aiModels";
import { formatCapabilityBytes } from "../capabilities/capabilityPresentation";
import { useImageAccess } from "./useImageAccess";

type Props = {
  baseUrl: string;
  gateways: Record<ImageChannel, AiStatus | undefined>;
  configure: (channel: ImageChannel) => void;
};

/** Reuse the model center's saved gateways, but never its fallback model or permission state. */
export function AiImageForm({ baseUrl, gateways, configure }: Props) {
  const { t, tf } = useUiText();
  const {
    config, draft, setDraft, models, busy, error, reload, discover, changeChannel, changeModel, canGrant, persist,
  } = useImageAccess(baseUrl);
  const disabled = busy !== null;
  const status = (
    <>
      <div className="ai-runtime-bar">
        <div className="ai-runtime-bar__status" role="status">
          {config ? (
            <Badge tone={config.enabled ? "success" : "neutral"}>
              {t(config.enabled ? "settings.images.active" : config.granted
                ? "settings.images.suspended" : "settings.images.inactive")}
            </Badge>
          ) : null}
          {busy === "load" ? <span>{t("settings.images.loading")}</span> : null}
          {config?.enabled ? <small>{config.baseUrl} · {config.model}</small> : null}
        </div>
        <div className="ai-runtime-bar__actions">
          <Button compact variant="quiet" disabled={disabled} onClick={() => void reload()}>
            {t("settings.images.reload")}
          </Button>
          {config?.granted ? (
            <Button compact variant="danger" loading={busy === "revoke"}
              disabled={disabled && busy !== "discover"} onClick={() => void persist(true)}>
              {t("settings.images.revoke")}
            </Button>
          ) : null}
        </div>
      </div>
      {error ? <Notice role="alert" tone="danger">{t(error)}</Notice> : null}
      {config?.reason ? <Notice tone="warning">{t(`settings.images.${config.reason}`)}</Notice> : null}
    </>
  );
  if (!draft || !config) return status;

  const { channel, model, operations, allowedDeviceIds } = draft;
  const { limits } = config;
  const origin = config.origins[channel];
  const slot = gateways[channel];
  const access = slot?.base_url === origin ? slot?.origin_kind : undefined;
  const hasToken = channel === config.channel ? config.hasToken : slot?.base_url === origin && slot?.has_token;
  const listed = models?.includes(model);
  return (
    <div className="ai-image-form">
      {status}
      <div className="settings-network-row">
        <div className="settings-network-row__label">
          <strong>{t("settings.images.destination")}</strong>
          <span>{t("settings.images.routeHint")}</span>
        </div>
        <div className="ai-image-controls">
          <Select aria-label={t("settings.images.destination")} disabled={disabled} value={channel}
            onChange={(event) => changeChannel(event.currentTarget.value as ImageChannel)}>
            <option value="gateway1">{t("settings.ai.target.gateway1")}</option>
            <option value="gateway2">{t("settings.ai.target.gateway2")}</option>
          </Select>
          <Button compact variant="quiet" disabled={disabled} onClick={() => configure(channel)}>
            {t("settings.images.configure")}
          </Button>
        </div>
      </div>
      <div className="settings-network-row">
        <div className="settings-network-row__label">
          <strong className="ai-image-destination">{origin ?? t("settings.ai.channelUnconfigured")}</strong>
          {origin ? (
            <span>
              {access === "loopback" || access === "lan" || access === "remote"
                ? `${t(`settings.images.${access}`)} · ` : ""}
              {t(hasToken ? "settings.images.bearer" : "settings.images.noToken")}
            </span>
          ) : null}
        </div>
        <Button compact loading={busy === "discover"} disabled={disabled || !origin} onClick={() => void discover()}>
          {t("settings.images.probe")}
        </Button>
      </div>
      <div className="settings-network-row">
        <div className="settings-network-row__label">
          <strong>{t("settings.images.model")}</strong>
          <span role="status">
            {models ? tf("settings.images.directory", { count: models.length }) : t("settings.images.probeHint")}
          </span>
          {models && model && !listed ? <span>{t("settings.images.missingModel")}</span> : null}
        </div>
        <div className="ai-image-controls">
          <Select aria-label={t("settings.images.model")} disabled={disabled || !models?.length}
            value={listed ? model : ""} onChange={(event) => changeModel(event.currentTarget.value)}>
            <option value="" disabled>{!models && model ? model : t("settings.images.selectModel")}</option>
            {models?.map((id) => <option key={id} value={id}>{id}</option>)}
          </Select>
        </div>
      </div>
      <div className="settings-network-row">
        <div className="settings-network-row__label">
          <strong>{t("settings.images.timeout")}</strong>
          <span>{t("settings.images.timeoutHint")}</span>
        </div>
        <Input type="number" min={1} max={300} step={1} className="settings-network-row__control"
          aria-label={t("settings.images.timeout")} value={draft.timeoutSeconds || ""} disabled={disabled}
          onChange={(event) => setDraft({ ...draft, timeoutSeconds: Number(event.currentTarget.value) })} />
      </div>

      <div className="ai-catalog__header">
        <h4>{t("settings.images.access")}</h4>
        <Badge tone="warning">{t("settings.images.unverified")}</Badge>
      </div>
      <div className="settings-network-row settings-network-row--stacked">
        <div className="settings-network-row__label">
          <strong>{t("settings.images.callers")}</strong>
          <span>{t("settings.images.independent")}</span>
        </div>
        <Checkbox label={t("settings.images.localAdmin")} checked={draft.allowLocalAdmin} disabled={disabled}
          onChange={(event) => setDraft({ ...draft, allowLocalAdmin: event.target.checked })} />
        {config.devices.length ? (
          <MultiSelect compact className="ai-image-devices" label={t("settings.images.devices")}
            values={allowedDeviceIds} disabled={disabled}
            options={config.devices.map(({ name, deviceId }) => ({
              value: deviceId, label: name ? `${name} · ${deviceId}` : deviceId,
            }))}
            onValuesChange={(ids) => setDraft({ ...draft, allowedDeviceIds: ids })} />
        ) : <span className="ai-muted-note">{t("settings.images.noDevices")}</span>}
      </div>
      <div className="settings-network-row settings-network-row--stacked">
        <div className="settings-network-row__label">
          <strong>{t("settings.images.operations")}</strong>
          <span>{t("settings.images.testHint")}</span>
        </div>
        <div className="ai-image-controls">
          {imageOperations.map((operation) => (
            <Checkbox key={operation} value={operation} label={t(`settings.images.op.${operation}`)}
              checked={operations.includes(operation)} disabled={disabled}
              onChange={(event) => setDraft({
                ...draft,
                operations: event.target.checked ? [...operations, operation] : operations.filter((op) => op !== operation),
              })} />
          ))}
        </div>
        <span className="ai-muted-note">{tf("settings.images.limits", {
          formats: limits.formats.join(", ").toUpperCase(),
          side: limits.maxSide,
          references: limits.maxReferences,
          layers: limits.maxLayers,
          perImage: formatCapabilityBytes(limits.maxImageBytes),
          input: formatCapabilityBytes(limits.maxInputBytes),
          output: formatCapabilityBytes(limits.maxOutputBytes),
          prompt: formatCapabilityBytes(limits.maxPromptBytes),
          decoded: formatCapabilityBytes(limits.maxDecodedBytes),
        })}</span>
      </div>
      <div className="settings-network-row">
        <div className="settings-network-row__label">
          <strong>{t("settings.images.privacy")}</strong>
          <span>{t("settings.images.requirements")}</span>
        </div>
        <Button compact variant="primary" loading={busy === "save"} disabled={disabled || !canGrant}
          onClick={() => void persist(false)}>
          {t("settings.images.authorize")}
        </Button>
      </div>
    </div>
  );
}
