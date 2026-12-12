import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const readSource = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const settingsSections = readSource("../components/settings/LoomSettingsSections.tsx");
const settingsController = readSource("../components/settings/useSettingsPanelController.ts");
const capabilityController = readSource(
  "../components/settings/capabilities/useCapabilityExtensionsController.ts",
);
const capabilityPanel = readSource(
  "../components/settings/capabilities/CapabilityExtensionsPanel.tsx",
);
const capabilitySettings = readSource(
  "../components/settings/capabilities/CapabilitySettingsEditor.tsx",
);
const capabilityStyles = readSource("../styles/settings-capabilities.css");
const capabilityApi = readSource("./loomApi/capabilities.ts");
const permissionDialog = readSource(
  "../components/settings/capabilities/CapabilityPermissionDialog.tsx",
);
const officialOcrCard = readSource(
  "../components/settings/capabilities/OfficialOcrCapabilityCard.tsx",
);

test("capability lifecycle owns an independent Loom settings section", () => {
  assert.match(settingsSections, /id="capabilities"[\s\S]*?<CapabilityExtensionsPanel/);
  assert.doesNotMatch(settingsController, /listCapabilityPlugins|installCatalogCapability/);
  assert.doesNotMatch(capabilityController, /saveLoomSettings|setDraft/);
  assert.match(capabilityController, /operationRef\.current/);
  assert.match(capabilityPanel, /<CapabilitySession key=\{props.baseUrl\}/);
  assert.match(capabilityController, /await approveCapabilityPermissions\([\s\S]*?if \(!isCurrent\(\)\) return;/);
});

test("capability UI renders compact auto-fill small cards without expanded inline metadata or permission walls", () => {
  assert.match(capabilityPanel, /settings\.capabilities\.tabInstalledCount/);
  assert.match(capabilityPanel, /settings\.capabilities\.installLocalZip/);
  assert.match(capabilityPanel, /settings\.capabilities\.tabCatalog/);
  assert.match(capabilityPanel, /<TabsRoot asChild value=\{tab\}/);
  assert.match(capabilityPanel, /<TabList className="capability-settings__tabs" label=\{t\("settings\.capabilities\.sourceTabsAria"\)\}>/);
  for (const value of ["installed", "catalog"]) {
    assert.ok(capabilityPanel.includes(`<Tab value="${value}">`));
    assert.ok(capabilityPanel.includes(`<TabPanel value="${value}">`));
  }
  assert.doesNotMatch(
    capabilityPanel,
    /capability-evidence-grid|capability-permission-summary|capability-publisher|shortCapabilityDigest/,
  );
  assert.match(
    capabilityStyles,
    /\.capability-card-grid\s*\{[\s\S]*?grid-template-columns:\s*repeat\(auto-fill,\s*minmax\(min\(100%,\s*236px\),\s*1fr\)\);/,
  );
});

test("official OCR quick install reuses the signed catalog lifecycle", () => {
  assert.match(officialOcrCard, /neuro\.official\/ocr/);
  assert.match(officialOcrCard, /settings\.capabilities\.ocr\.installAction/);
  assert.match(officialOcrCard, /settings\.capabilities\.ocr\.catalogOnlyNote/);
  assert.match(capabilityPanel, /controller\.installFromCatalog\(item\)/);
  assert.doesNotMatch(officialOcrCard, /fetch\(|installLocalCapability|https?:\/\//);
  assert.match(officialOcrCard, /aria-live="polite"/);
  assert.match(officialOcrCard, /disabled=\{busy \|\| loading \|\| !canInstall\}/);
});

test("permission review displays digest-bound evidence before activation", () => {
  assert.match(permissionDialog, /settings\.capabilities\.review\.description/);
  assert.match(permissionDialog, /review\.digest/);
  assert.match(permissionDialog, /review\.permissions\.map/);
  assert.match(permissionDialog, /from "@neuro\/ui"/);
  assert.match(permissionDialog, /<Dialog open title=/);
  assert.match(permissionDialog, /busy=\{busy\} initialFocusRef=\{confirmRef\}/);
  assert.doesNotMatch(permissionDialog, /querySelectorAll|createPortal|previousFocus|addEventListener/);
});

test("plugin settings open in a modal Dialog instead of an inline card Disclosure", () => {
  assert.match(capabilityPanel, /<CapabilitySettingsEditor/);
  assert.match(capabilitySettings, /<Dialog[\s\S]*?className="capability-settings-dialog"/);
  assert.doesNotMatch(capabilitySettings, /<Disclosure\b/);
  assert.match(capabilitySettings, /snapshot\.fields\.flatMap/);
  assert.match(capabilitySettings, /hasOwnProperty\.call\(snapshot\.settings\.values/);
  assert.match(capabilitySettings, /saveCapabilitySettings/);
  assert.doesNotMatch(capabilitySettings, /saveLoomSettings|dangerouslySetInnerHTML/);
  assert.match(capabilityApi, /pluginPath\(qualifiedId, "settings"\)/);
  assert.match(capabilityApi, /expectedRevision/);
  assert.match(capabilityApi, /packageDigest/);
});

test("capability presentation uses standard primitives and field-owned unique associations", () => {
  for (const text of [capabilityPanel, capabilitySettings, officialOcrCard]) {
    assert.match(text, /from "@neuro\/ui"/);
    assert.doesNotMatch(
      text,
      /<button\b|<(?:input|select)\b(?![^>]*type="file")|className="(?:ghost-button|signal-button|danger-button)"/,
    );
    assert.doesNotMatch(text, /Capability Plugins|Official Capability|capability-status--/);
  }
  assert.match(capabilitySettings, /<Field label=\{field\.title \?\? field\.id\}>/);
  assert.doesNotMatch(capabilitySettings, /field\.id\.replace|inputId|id=\{/);
  assert.match(capabilitySettings, /<Switch[\s\S]*?checked=\{value === true\}/);
  assert.match(capabilitySettings, /setSaving\(true\);\s+setError\(null\);/);
});
