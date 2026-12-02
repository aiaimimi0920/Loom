// Settings PUT replaces the whole document. Defaults describe its fixed fields,
// but must never stand in for a missing/malformed online snapshot.
import { DEFAULT_LOOM_SETTINGS } from "./defaults.ts";
import type { LoomSettings } from "./settingsTypes.ts";

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);

function matchesFields(value: unknown, shape: unknown): boolean {
  if (typeof shape === "number") return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
  if (!record(shape)) return typeof value === typeof shape;
  return record(value) && Object.entries(shape).every(([key, field]) => matchesFields(value[key], field));
}

const { shortcuts, quick_bindings: _bindings, ...fixedFields } = DEFAULT_LOOM_SETTINGS;
export function readSettingsDocument(response: unknown): LoomSettings {
  const value = record(response) ? response.settings : null;
  if (!record(value) || !matchesFields(value, fixedFields)
    || !record(value.shortcuts) || !Object.entries(value.shortcuts).every(([id, entry]) =>
      record(entry) && entry.id === id && matchesFields(entry, shortcuts.capture))
    || !Array.isArray(value.quick_bindings) || !value.quick_bindings.every(entry =>
      matchesFields(entry, { id: "", art: "", key: "" }))) {
    throw new Error("Invalid /v1/settings document");
  }
  // Keep the actual snapshot, including empty maps, non-preset values and newer fields.
  return value as unknown as LoomSettings;
}
