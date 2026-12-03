import assert from "node:assert/strict";
import test from "node:test";
import { DEFAULT_LOOM_SETTINGS } from "./defaults.ts";
import { readSettingsDocument } from "./settingsDocument.ts";

test("online settings preserve the entire document without filling intentionally empty collections", () => {
  const loaded = structuredClone(DEFAULT_LOOM_SETTINGS);
  loaded.general.language = "zh-Hans";
  loaded.general.minimize_to_tray = false;
  loaded.shortcuts = {};
  loaded.loom_cache.art_cache_retention_days = 17;
  assert.equal(readSettingsDocument({ settings: loaded }), loaded);
});

test("incomplete or malformed success envelopes are not writable settings snapshots", () => {
  for (const response of [null, {}, { settings: {} }, ...[
    { mcp: null }, { general: { theme: "dark" } }, { shortcuts: [] },
    { shortcuts: { other: DEFAULT_LOOM_SETTINGS.shortcuts.capture } }, { quick_bindings: [null] },
    { loom_cache: { ...DEFAULT_LOOM_SETTINGS.loom_cache, art_cache_max_bytes: 2 ** 54 } },
  ].map(patch => ({ settings: { ...DEFAULT_LOOM_SETTINGS, ...patch } }))]) {
    assert.throws(() => readSettingsDocument(response), /Invalid \/v1\/settings/);
  }
});
