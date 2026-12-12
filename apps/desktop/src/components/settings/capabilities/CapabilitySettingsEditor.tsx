// Renders manifest-declared capability settings and optional AI model binding inside a compact modal dialog.
import { useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Button, Dialog, EmptyState, Field, Input, Notice, Select, Switch } from "@neuro/ui";
import { uiText, useUiText } from "../../../i18n/index.ts";
import {
  getCapabilitySettings,
  saveCapabilitySettings,
  type CapabilityPluginRecord,
  type CapabilitySettingField,
  type CapabilitySettingsSnapshot,
} from "../../../services/loomApi";
import type { CapabilityModelBinding, ModelPackageGroups } from "../../../services/loomApi/aiModels";
import { pushAppToast } from "../../feedback/AppFeedback";
import { CapabilityModelSelector } from "./CapabilityModelSelector";

const fieldDefault = (field: CapabilitySettingField): unknown => {
  if (field.payload.default !== undefined) return field.payload.default;
  if (field.payload.type === "boolean") return false;
  if (field.payload.type === "number") return 0;
  if (field.payload.type === "enum") return field.payload.options?.[0] ?? "";
  return "";
};

function CapabilitySettingControl({
  field,
  value,
  disabled,
  onChange,
}: {
  field: CapabilitySettingField;
  value: unknown;
  disabled: boolean;
  onChange: (value: unknown) => void;
}) {
  if (field.payload.type === "boolean") {
    return (
      <Field label={field.title ?? field.id}>
        <Switch
          checked={value === true}
          disabled={disabled}
          onChange={(event) => onChange(event.currentTarget.checked)}
        />
      </Field>
    );
  }
  return (
    <Field label={field.title ?? field.id}>
      {field.payload.type === "enum" ? (
        <Select
          value={typeof value === "string" ? value : ""}
          disabled={disabled}
          onChange={(event) => onChange(event.currentTarget.value)}
        >
          {(field.payload.options ?? []).map((option) => (
            <option key={option} value={option}>
              {option}
            </option>
          ))}
        </Select>
      ) : (
        <Input
          type={field.payload.type === "number" ? "number" : "text"}
          value={typeof value === "string" || typeof value === "number" ? value : ""}
          disabled={disabled}
          onChange={(event) =>
            onChange(
              field.payload.type === "number"
                ? Number.isFinite(event.currentTarget.valueAsNumber)
                  ? event.currentTarget.valueAsNumber
                  : undefined
                : event.currentTarget.value,
            )
          }
        />
      )}
    </Field>
  );
}

export function CapabilitySettingsEditor({
  plugin,
  baseUrl,
  disabled,
  usesAi = false,
  modelBinding,
  modelGroups,
  onChangeModel,
  onConfigureAi,
  onClose,
  onRollback,
}: {
  plugin: CapabilityPluginRecord | null;
  baseUrl: string;
  disabled: boolean;
  usesAi?: boolean;
  modelBinding?: CapabilityModelBinding | null;
  modelGroups?: ModelPackageGroups;
  onChangeModel?: (next: CapabilityModelBinding | null) => void;
  onConfigureAi?: () => void;
  onClose: () => void;
  onRollback?: (plugin: CapabilityPluginRecord) => void;
}) {
  const { t } = useUiText();
  const [snapshot, setSnapshot] = useState<CapabilitySettingsSnapshot | null>(null);
  const [draft, setDraft] = useState<Record<string, unknown>>({});
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const generationRef = useRef(0);
  const qualifiedId = plugin?.qualifiedId ?? "";
  const activeDigest = plugin?.activeDigest ?? "";

  useLayoutEffect(() => {
    setSnapshot(null);
    setDraft({});
    setError(null);
    setSaving(false);
    if (!qualifiedId) return;
    const generation = ++generationRef.current;
    const request = new AbortController();
    setLoading(true);
    void getCapabilitySettings(baseUrl, qualifiedId, request.signal)
      .then((next) => {
        if (generation !== generationRef.current) return;
        setSnapshot(next);
        setDraft(next.settings.values);
        setError(null);
      })
      .catch((reason: unknown) => {
        if (generation === generationRef.current) {
          setError(
            reason instanceof Error
              ? reason.message
              : uiText("settings.capabilities.pluginSettings.loadFailed"),
          );
        }
      })
      .finally(() => {
        if (generation === generationRef.current) setLoading(false);
      });
    return () => {
      generationRef.current += 1;
      request.abort();
    };
  }, [activeDigest, baseUrl, qualifiedId]);

  const editableFields = useMemo(
    () =>
      snapshot?.fields.filter((field) =>
        ["string", "number", "boolean", "enum"].includes(field.payload.type),
      ) ?? [],
    [snapshot],
  );

  const save = useCallback(async () => {
    if (!snapshot || disabled || saving || !qualifiedId) return;
    const generation = generationRef.current;
    setSaving(true);
    setError(null);
    try {
      const editableIds = new Set(editableFields.map((field) => field.id));
      const values = Object.fromEntries(
        snapshot.fields.flatMap((field) => {
          if (editableIds.has(field.id)) {
            return [[field.id, draft[field.id] ?? fieldDefault(field)]];
          }
          return Object.prototype.hasOwnProperty.call(snapshot.settings.values, field.id)
            ? [[field.id, snapshot.settings.values[field.id]]]
            : [];
        }),
      );
      const settings = await saveCapabilitySettings(
        baseUrl,
        qualifiedId,
        snapshot.settings.revision,
        snapshot.packageDigest,
        values,
      );
      if (generation !== generationRef.current) return;
      setSnapshot({ ...snapshot, settings });
      setDraft(settings.values);
      pushAppToast({ level: "info", text: uiText("settings.capabilities.pluginSettings.savedToast") });
      onClose();
    } catch (reason) {
      if (generation !== generationRef.current) return;
      setError(
        reason instanceof Error ? reason.message : uiText("settings.capabilities.pluginSettings.saveFailed"),
      );
    } finally {
      if (generation === generationRef.current) setSaving(false);
    }
  }, [baseUrl, disabled, draft, editableFields, onClose, qualifiedId, saving, snapshot]);

  if (!plugin) return null;

  return (
    <Dialog
      open
      title={plugin.name}
      busy={saving || disabled}
      className="capability-settings-dialog"
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !saving) onClose();
      }}
    >
      <div className="capability-plugin-settings__body">
        {usesAi && modelGroups && onChangeModel ? (
          <Field label={t("settings.ai.capability.modelLabel")}>
            <CapabilityModelSelector
              ariaLabel={`${plugin.name} ${t("settings.ai.capability.modelLabel")}`}
              binding={modelBinding}
              groups={modelGroups}
              disabled={disabled || saving}
              onChange={onChangeModel}
              onConfigureAi={onConfigureAi}
            />
          </Field>
        ) : null}
        {loading ? <Notice>{t("settings.capabilities.pluginSettings.loading")}</Notice> : null}
        {error ? <Notice tone="danger">{error}</Notice> : null}
        {!loading && snapshot && editableFields.length === 0 && !usesAi ? (
          <EmptyState title={t("settings.capabilities.pluginSettings.empty")} compact />
        ) : null}
        {editableFields.map((field) => (
          <CapabilitySettingControl
            key={field.id}
            field={field}
            value={draft[field.id] ?? fieldDefault(field)}
            disabled={disabled || saving}
            onChange={(value) => setDraft((current) => ({ ...current, [field.id]: value }))}
          />
        ))}
      </div>
      <footer className="n-dialog-actions capability-settings-dialog__footer">
        <div>
          {plugin.previousDigest && onRollback ? (
            <Button
              compact
              type="button"
              disabled={disabled || saving}
              onClick={() => {
                onClose();
                onRollback(plugin);
              }}
            >
              {t("settings.capabilities.rollbackAction")}
            </Button>
          ) : null}
        </div>
        <div className="capability-settings-dialog__actions-right">
          <Button compact variant="quiet" type="button" disabled={saving} onClick={onClose}>
            {t("settings.capabilities.review.cancel")}
          </Button>
          {editableFields.length > 0 ? (
            <Button
              compact
              variant="primary"
              type="button"
              loading={saving}
              disabled={disabled || loading}
              onClick={() => void save()}
            >
              {t("settings.capabilities.pluginSettings.saveAction")}
            </Button>
          ) : null}
        </div>
      </footer>
    </Dialog>
  );
}
