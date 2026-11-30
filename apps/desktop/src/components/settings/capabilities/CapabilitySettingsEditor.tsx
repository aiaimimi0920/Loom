// Renders bounded, manifest-declared fields without loading plugin UI code.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Button, Disclosure, EmptyState, Field, Input, Notice, Select, Switch } from "@neuro/ui";
import { uiText, useUiText } from "../../../i18n/index.ts";
import {
  getCapabilitySettings,
  saveCapabilitySettings,
  type CapabilitySettingField,
  type CapabilitySettingsSnapshot,
} from "../../../services/loomApi";
import { pushAppToast } from "../../feedback/AppFeedback";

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
      <Field label={field.title ?? field.id} description={field.payload.description}>
        <Switch checked={value === true} disabled={disabled} onChange={(event) => onChange(event.currentTarget.checked)} />
      </Field>
    );
  }
  return (
    <Field label={field.title ?? field.id} description={field.payload.description}>
      {field.payload.type === "enum" ? (
        <Select value={typeof value === "string" ? value : ""} disabled={disabled} onChange={(event) => onChange(event.currentTarget.value)}>
          {(field.payload.options ?? []).map((option) => <option key={option} value={option}>{option}</option>)}
        </Select>
      ) : (
        <Input
          type={field.payload.type === "number" ? "number" : "text"}
          value={typeof value === "string" || typeof value === "number" ? value : ""}
          disabled={disabled}
          onChange={(event) => onChange(field.payload.type === "number"
            ? (Number.isFinite(event.currentTarget.valueAsNumber) ? event.currentTarget.valueAsNumber : undefined)
            : event.currentTarget.value)}
        />
      )}
    </Field>
  );
}

export function CapabilitySettingsEditor({
  baseUrl,
  qualifiedId,
  disabled,
}: {
  baseUrl: string;
  qualifiedId: string;
  disabled: boolean;
}) {
  const { t } = useUiText();
  const [open, setOpen] = useState(false);
  const [snapshot, setSnapshot] = useState<CapabilitySettingsSnapshot | null>(null);
  const [draft, setDraft] = useState<Record<string, unknown>>({});
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const generationRef = useRef(0);

  useEffect(() => {
    if (!open) return;
    const generation = ++generationRef.current;
    setLoading(true);
    void getCapabilitySettings(baseUrl, qualifiedId).then((next) => {
      if (generation !== generationRef.current) return;
      setSnapshot(next);
      setDraft(next.settings.values);
      setError(null);
    }).catch((reason: unknown) => {
      if (generation === generationRef.current) {
        setError(reason instanceof Error ? reason.message : uiText("settings.capabilities.pluginSettings.loadFailed"));
      }
    }).finally(() => {
      if (generation === generationRef.current) setLoading(false);
    });
    return () => { generationRef.current += 1; };
  }, [baseUrl, open, qualifiedId]);

  const editableFields = useMemo(() => snapshot?.fields.filter((field) =>
    ["string", "number", "boolean", "enum"].includes(field.payload.type)) ?? [], [snapshot]);
  const save = useCallback(async () => {
    if (!snapshot || saving) return;
    setSaving(true);
    setError(null);
    try {
      const editableIds = new Set(editableFields.map((field) => field.id));
      const values = Object.fromEntries(snapshot.fields.flatMap((field) => {
        if (editableIds.has(field.id)) {
          return [[field.id, draft[field.id] ?? fieldDefault(field)]];
        }
        return Object.prototype.hasOwnProperty.call(snapshot.settings.values, field.id)
          ? [[field.id, snapshot.settings.values[field.id]]]
          : [];
      }));
      const settings = await saveCapabilitySettings(
        baseUrl,
        qualifiedId,
        snapshot.settings.revision,
        snapshot.packageDigest,
        values,
      );
      setSnapshot({ ...snapshot, settings });
      setDraft(settings.values);
      pushAppToast({ level: "info", text: uiText("settings.capabilities.pluginSettings.savedToast") });
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : uiText("settings.capabilities.pluginSettings.saveFailed"));
    } finally {
      setSaving(false);
    }
  }, [baseUrl, draft, editableFields, qualifiedId, saving, snapshot]);

  return (
    <Disclosure className="capability-plugin-settings" title={t("settings.capabilities.pluginSettings.title")} open={open} onOpenChange={setOpen}>
      {open ? <div className="capability-plugin-settings__body">
        {loading ? <Notice>{t("settings.capabilities.pluginSettings.loading")}</Notice> : null}
        {error ? <Notice tone="danger">{error}</Notice> : null}
        {!loading && snapshot && editableFields.length === 0 ? <EmptyState title={t("settings.capabilities.pluginSettings.empty")} compact /> : null}
        {editableFields.map((field) => <CapabilitySettingControl
          key={field.id}
          field={field}
          value={draft[field.id] ?? fieldDefault(field)}
          disabled={disabled || saving}
          onChange={(value) => setDraft((current) => ({ ...current, [field.id]: value }))}
        />)}
        {editableFields.length ? <Button compact variant="primary" loading={saving} disabled={disabled || loading} onClick={() => void save()}>{t("settings.capabilities.pluginSettings.saveAction")}</Button> : null}
      </div> : null}
    </Disclosure>
  );
}
