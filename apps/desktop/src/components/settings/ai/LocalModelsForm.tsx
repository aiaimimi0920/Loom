import { Badge, Button, Dialog, EmptyState, Field, Input, Panel, Select } from "@neuro/ui";
import { useMemo, useState } from "react";
import { useUiText } from "../../../i18n/index.ts";
import {
  type AiModelInventory,
  type AiSettings,
  cancelAiDownload,
  deleteAiModel,
  displayModelName,
  type ModelDownloadRequest,
  pauseAiDownload,
  startAiDownload,
  stopAiRuntime,
} from "../../../services/loomApi/aiModels";
import { requestAppConfirmation } from "../../feedback/AppFeedback";
import { formatCapabilityBytes } from "../capabilities/capabilityPresentation";
import type { RunAiAction } from "./AiModelSettingsPanel";

type CatalogFilter = "all" | "lightweight" | "translation" | "general" | "reasoning";

function formatSpeed(bytesPerSec?: number): string {
  if (!bytesPerSec || bytesPerSec <= 0) return "";
  return `${formatCapabilityBytes(bytesPerSec)}/s`;
}

export function LocalModelsForm({
  baseUrl,
  inventory,
  disabled,
  run,
  save,
  openFolder,
}: {
  baseUrl: string;
  inventory: AiModelInventory;
  disabled: boolean;
  run: RunAiAction;
  save: (settings: AiSettings) => Promise<void>;
  openFolder?: () => Promise<void>;
}) {
  const { t, tf } = useUiText();
  const [search, setSearch] = useState("");
  const [category, setCategory] = useState<CatalogFilter>("all");
  const [customOpen, setCustomOpen] = useState(false);
  const [customUrl, setCustomUrl] = useState("");
  const [customSha, setCustomSha] = useState("");

  const savedLocal = inventory.settings.local;
  const activeDefaultModel = savedLocal.source === "managed" ? savedLocal.model : null;
  const download = inventory.download;
  const isTransferActive = Boolean(
    download &&
      ["downloading", "paused", "verifying", "installing", "cancelling"].includes(download.state),
  );
  const canPauseToggle = Boolean(download && ["downloading", "paused"].includes(download.state));
  const canCancel = Boolean(
    download && ["downloading", "paused", "verifying"].includes(download.state),
  );

  const installedSet = useMemo(
    () => new Set(inventory.models.map((item) => item.name.toLowerCase())),
    [inventory.models],
  );
  const catalogByFile = useMemo(
    () => new Map(inventory.recommendations.map((rec) => [rec.file.toLowerCase(), rec])),
    [inventory.recommendations],
  );

  const filteredCatalog = useMemo(() => {
    const q = search.trim().toLowerCase();
    return inventory.recommendations.filter((rec) => {
      if (category !== "all") {
        const matchCat =
          category === "reasoning"
            ? rec.category === "reasoning" || rec.category === "coding"
            : rec.category === category;
        if (!matchCat) return false;
      }
      if (!q) return true;
      return (
        rec.name.toLowerCase().includes(q) ||
        rec.file.toLowerCase().includes(q) ||
        (rec.family ?? "").toLowerCase().includes(q) ||
        (rec.params ?? "").toLowerCase().includes(q)
      );
    });
  }, [category, inventory.recommendations, search]);

  const start = (req: ModelDownloadRequest) => run(() => startAiDownload(baseUrl, req));

  const handleSetDefault = (modelName: string) => {
    void run(
      () =>
        save({
          ...inventory.settings,
          local: { source: "managed", model: modelName },
        }),
      t("settings.ai.saved"),
    );
  };

  const handleDelete = async (modelName: string) => {
    const label = displayModelName(modelName, inventory.recommendations);
    const accepted = await requestAppConfirmation({
      title: t("settings.ai.delete"),
      message: tf("settings.ai.confirmDelete", { model: label }),
      confirmLabel: t("settings.ai.delete"),
    });
    if (accepted) {
      await run(() => deleteAiModel(baseUrl, modelName));
    }
  };

  const idleOptions = useMemo(() => {
    const presets = [60, 300, 900, 1800, 3600];
    return presets.includes(inventory.settings.idleSeconds)
      ? presets
      : [...presets, inventory.settings.idleSeconds].sort((a, b) => a - b);
  }, [inventory.settings.idleSeconds]);

  const progressRatio =
    download?.totalBytes && download.totalBytes > 0
      ? Math.min(100, Math.round((download.receivedBytes / download.totalBytes) * 100))
      : null;

  return (
    <div className="ai-local-panel">
      <div className="ai-runtime-bar">
        <div className="ai-runtime-bar__status">
          <span className="ai-status-dot" data-state={inventory.runtime.state} aria-hidden="true" />
          <strong role="status">
            {inventory.runtime.state === "running" && inventory.runtime.activeModel
              ? `${t("settings.ai.runtime.running")} · ${displayModelName(inventory.runtime.activeModel, inventory.recommendations)}`
              : t(`settings.ai.runtime.${inventory.runtime.state}`)}
          </strong>
          {inventory.runtime.idleRemainingSeconds !== null ? (
            <small>{tf("settings.ai.idleRemaining", { seconds: inventory.runtime.idleRemainingSeconds })}</small>
          ) : null}
          {!inventory.runtimeAvailable ? (
            <Badge tone="warning">{t("settings.ai.runtimeMissing")}</Badge>
          ) : null}
        </div>

        <div className="ai-runtime-bar__actions">
          {!inventory.runtimeAvailable && inventory.runtimeDownloadAvailable ? (
            <Button
              compact
              variant="primary"
              disabled={disabled || isTransferActive}
              onClick={() => void start({ kind: "runtime" })}
            >
              {t("settings.ai.installRuntime")}
            </Button>
          ) : null}

          <label className="ai-runtime-bar__idle">
            <span>{t("settings.ai.idleLabel")}</span>
            <Select
              className="ai-runtime-bar__idle-select"
              aria-label={t("settings.ai.idleLabel")}
              value={inventory.settings.idleSeconds}
              disabled={disabled}
              onChange={(event) => {
                const idleSeconds = Number(event.currentTarget.value);
                void run(() => save({ ...inventory.settings, idleSeconds }), t("settings.ai.saved"));
              }}
            >
              {idleOptions.map((sec) => (
                <option key={sec} value={sec}>
                  {tf("settings.ai.idleMinutes", { minutes: Math.max(1, Math.round(sec / 60)) })}
                </option>
              ))}
            </Select>
          </label>

          {inventory.runtime.state !== "stopped" ? (
            <Button compact variant="quiet" disabled={disabled} onClick={() => void run(() => stopAiRuntime(baseUrl))}>
              {t("settings.ai.stop")}
            </Button>
          ) : null}

          {openFolder ? (
            <Button compact variant="quiet" disabled={disabled} onClick={() => void openFolder()}>
              {t("settings.ai.openFolder")}
            </Button>
          ) : null}

          <Button
            compact
            variant="quiet"
            disabled={disabled || isTransferActive}
            onClick={() => setCustomOpen(true)}
          >
            {t("settings.ai.customBtn")}
          </Button>
        </div>
      </div>

      {download && (isTransferActive || download.state === "failed") ? (
        <div className="ai-download-card" data-state={download.state}>
          <div className="ai-download-card__top">
            <div className="ai-download-card__title">
              <strong>{download.file}</strong>
              <Badge tone={download.state === "failed" ? "warning" : "neutral"}>
                {download.downloadEngine === "libaria2"
                  ? t("settings.ai.engineBadgeLibaria2")
                  : t("settings.ai.engineBadgeLoom")}
              </Badge>
              <span>{t(`settings.ai.download.${download.state}`)}</span>
            </div>
            <div className="ai-download-card__actions">
              {canPauseToggle ? (
                <Button
                  compact
                  variant="quiet"
                  disabled={disabled}
                  onClick={() =>
                    void run(() =>
                      pauseAiDownload(baseUrl, download.id, download.state !== "paused"),
                    )
                  }
                >
                  {t(download.state === "paused" ? "settings.ai.resumeAction" : "settings.ai.pauseAction")}
                </Button>
              ) : null}
              {canCancel ? (
                <Button
                  compact
                  variant="quiet"
                  className="ai-danger-quiet"
                  disabled={disabled}
                  onClick={() => void run(() => cancelAiDownload(baseUrl, download.id, true))}
                >
                  {t("settings.ai.cancelAction")}
                </Button>
              ) : null}
            </div>
          </div>

          {isTransferActive ? (
            <div
              className="ai-progress-track"
              role="progressbar"
              aria-label={t("settings.ai.progress")}
              aria-valuemin={0}
              aria-valuemax={download.totalBytes ?? 100}
              aria-valuenow={download.totalBytes ? download.receivedBytes : undefined}
            >
              <div
                className="ai-progress-fill"
                data-indeterminate={progressRatio === null}
                style={progressRatio !== null ? { width: `${progressRatio}%` } : undefined}
              />
            </div>
          ) : null}

          <div className="ai-download-card__meta">
            <span>
              {formatCapabilityBytes(download.receivedBytes)}
              {download.totalBytes ? ` / ${formatCapabilityBytes(download.totalBytes)}` : ""}
              {progressRatio !== null ? ` (${progressRatio}%)` : ""}
              {download.speedBytesPerSec ? ` · ${formatSpeed(download.speedBytesPerSec)}` : ""}
            </span>
            {download.message ? <span className="ai-download-card__error">{download.message}</span> : null}
          </div>
        </div>
      ) : null}

      <div className="ai-section">
        <div className="settings-cloud-panel__header">
          <h4>
            {t("settings.ai.installedHeader")} ({inventory.models.length})
          </h4>
          {!openFolder ? <small className="ai-muted-note">{t("settings.ai.remoteFolder")}</small> : null}
        </div>
        {inventory.models.length > 0 ? (
          <div className="ai-installed-list">
            {inventory.models.map((model) => {
              const info = catalogByFile.get(model.name.toLowerCase());
              const isDefault = activeDefaultModel?.toLowerCase() === model.name.toLowerCase();
              return (
                <div className="ai-installed-row" key={model.name} data-default={isDefault}>
                  <div className="ai-installed-row__main">
                    <strong>{info ? info.name : model.name.replace(/\.gguf$/i, "")}</strong>
                    {info?.params ? <code>{info.params} · {info.quant}</code> : <code>{model.name}</code>}
                    <span>{formatCapabilityBytes(model.bytes)}</span>
                    {isDefault ? <Badge tone="success">{t("settings.ai.defaultBadge")}</Badge> : null}
                  </div>
                  <div className="ai-installed-row__actions">
                    {!isDefault ? (
                      <Button
                        compact
                        variant="quiet"
                        disabled={disabled}
                        onClick={() => handleSetDefault(model.name)}
                      >
                        {t("settings.ai.setDefault")}
                      </Button>
                    ) : null}
                    <Button
                      compact
                      variant="quiet"
                      className="ai-danger-quiet"
                      disabled={disabled}
                      onClick={() => void handleDelete(model.name)}
                    >
                      {t("settings.ai.delete")}
                    </Button>
                  </div>
                </div>
              );
            })}
          </div>
        ) : (
          <p className="ai-section__empty-inline">{t("settings.ai.installedEmpty")}</p>
        )}
      </div>

      <div className="ai-section">
        <div className="ai-catalog__header">
          <h4>
            {t("settings.ai.catalogHeader")} ({filteredCatalog.length})
          </h4>
          <div className="ai-catalog__filters">
            <div className="ai-filter-pills" role="group" aria-label={t("settings.ai.catalogHeader")}>
              {(["all", "lightweight", "translation", "general", "reasoning"] as const).map((cat) => (
                <Button
                  key={cat}
                  compact
                  variant="quiet"
                  type="button"
                  className="ai-filter-pill"
                  data-active={category === cat}
                  onClick={() => setCategory(cat)}
                >
                  {t(`settings.ai.cat.${cat}`)}
                </Button>
              ))}
            </div>
            <Input
              className="ai-catalog__search"
              value={search}
              placeholder={t("settings.ai.searchPlaceholder")}
              aria-label={t("settings.ai.searchPlaceholder")}
              onChange={(event) => setSearch(event.currentTarget.value)}
            />
          </div>
        </div>

        {filteredCatalog.length > 0 ? (
          <div className="ai-catalog-grid">
            {filteredCatalog.map((item) => {
              const installed = installedSet.has(item.file.toLowerCase());
              const tagKey = item.category ? `settings.ai.catTag.${item.category}` : "";
              return (
                <Panel className="ai-catalog-card" key={item.id} data-installed={installed}>
                  <div className="ai-catalog-card__top">
                    <h5 title={item.name}>{item.name}</h5>
                    {item.params ? (
                      <code className="ai-catalog-card__spec">
                        {item.params}
                        {item.quant ? ` · ${item.quant}` : ""}
                      </code>
                    ) : null}
                  </div>
                  <div className="ai-catalog-card__bottom">
                    <div className="ai-catalog-card__meta">
                      {tagKey ? <span className="ai-catalog-card__tag">{t(tagKey)}</span> : null}
                      <span>{formatCapabilityBytes(item.bytes)}</span>
                    </div>
                    {installed ? (
                      <Badge tone="neutral">{t("settings.ai.alreadyInstalled")}</Badge>
                    ) : (
                      <Button
                        compact
                        disabled={disabled || isTransferActive}
                        onClick={() => void start({ kind: "recommended", id: item.id })}
                      >
                        {t("settings.ai.download")}
                      </Button>
                    )}
                  </div>
                </Panel>
              );
            })}
          </div>
        ) : (
          <EmptyState compact title={t("settings.ai.noCatalogMatch")} />
        )}
      </div>

      <Dialog
        open={customOpen}
        title={t("settings.ai.customTitle")}
        className="capability-settings-dialog"
        onOpenChange={(open) => {
          if (!open) setCustomOpen(false);
        }}
      >
        <form
          className="capability-plugin-settings__body"
          onSubmit={(event) => {
            event.preventDefault();
            if (disabled || isTransferActive || !customUrl.trim()) return;
            const url = customUrl.trim();
            const sha = customSha.trim();
            setCustomOpen(false);
            setCustomUrl("");
            setCustomSha("");
            void start({ kind: "custom", url, ...(sha ? { sha256: sha } : {}) });
          }}
        >
          <Field label={t("settings.ai.customUrl")}>
            <Input
              type="url"
              required
              placeholder="https://huggingface.co/.../model.gguf"
              value={customUrl}
              onChange={(event) => setCustomUrl(event.currentTarget.value)}
            />
          </Field>
          <Field label={t("settings.ai.customSha")}>
            <Input
              value={customSha}
              pattern="[0-9A-Fa-f]{64}"
              placeholder={t("settings.ai.optional")}
              onChange={(event) => setCustomSha(event.currentTarget.value)}
            />
          </Field>
          <small className="ai-muted-note">{t("settings.ai.shaHint")}</small>
          <footer className="n-dialog-actions capability-settings-dialog__footer">
            <span />
            <div className="capability-settings-dialog__actions-right">
              <Button compact variant="quiet" type="button" onClick={() => setCustomOpen(false)}>
                {t("settings.ai.cancelAction")}
              </Button>
              <Button compact variant="primary" type="submit" disabled={disabled || isTransferActive}>
                {t("settings.ai.download")}
              </Button>
            </div>
          </footer>
        </form>
      </Dialog>
    </div>
  );
}
