// Protects NeuroDesign UI specification invariants across all Loom desktop surfaces.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { uiTextFor } from "../i18n/index.ts";
import { desktopStyleSource } from "./desktopStyleSource.ts";

const srcRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const componentsRoot = path.join(srcRoot, "components");

function collectTsxFiles(dir: string): string[] {
  const files: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      files.push(...collectTsxFiles(full));
    } else if (entry.isFile() && entry.name.endsWith(".tsx") && !entry.name.endsWith(".test.tsx")) {
      files.push(full);
    }
  }
  return files;
}

const readSrc = (relativePath: string) => readFileSync(path.join(srcRoot, relativePath), "utf8");

test("every settings section and sub-panel icon kind has an explicit SVG branch", () => {
  const model = readSrc("components/settings/settingsModel.tsx");
  const iconFnStart = model.indexOf("export function SettingsSectionIcon");
  assert.ok(iconFnStart >= 0, "SettingsSectionIcon must exist");
  const iconFnEnd = model.indexOf("export function SettingsGroupBand", iconFnStart);
  assert.ok(iconFnEnd > iconFnStart, "SettingsSectionIcon needs a bounded source range");
  const iconFnSource = model.slice(iconFnStart, iconFnEnd);
  const branches = iconFnSource.split(/^\s*(?=case\b|default:)/m);

  for (const kind of [
    "general",
    "shortcuts",
    "mcp",
    "art-store",
    "capabilities",
    "connection",
    "cloud",
    "account",
    "system",
    "network",
    "cache",
    "about",
  ]) {
    const branch = branches.find((source) => source.startsWith(`case "${kind}":`));
    assert.ok(branch, `missing icon branch for "${kind}"`);
    assert.match(branch, /:\s*return\s+<svg\s+\{\.\.\.iconProps\}>[\s\S]+?<\/svg>;/, `missing SVG in "${kind}" branch`);
  }
});

test("zero unmigrated native form or button controls remain outside explicit host facilities", () => {
  const allowedRawButtonOwners = new Set([
    path.normalize("otter/OtterCanvasNode.tsx"),
    path.normalize("settings/ShortcutSlotsEditor.tsx"),
  ]);
  const allowedHiddenFileInputOwners = new Set([
    path.normalize("art/FrameworkManagementDialog.tsx"),
    path.normalize("devices/WallImageImport.tsx"),
    path.normalize("mcp/McpServerDialog.tsx"),
    path.normalize("settings/capabilities/CapabilityExtensionsPanel.tsx"),
  ]);

  for (const file of collectTsxFiles(componentsRoot)) {
    const rel = path.relative(componentsRoot, file);
    const source = readFileSync(file, "utf8");

    assert.doesNotMatch(source, /<(?:select|textarea|details|table)\b/, `raw control in ${rel}`);
    if (!allowedRawButtonOwners.has(rel)) {
      assert.doesNotMatch(source, /<button\b/, `raw <button> in ${rel}`);
    }
    if (!allowedHiddenFileInputOwners.has(rel)) {
      assert.doesNotMatch(source, /<input\b/, `unexpected <input> in ${rel}`);
    } else {
      assert.equal([...source.matchAll(/<input\b/g)].length, 1, `expected single hidden file input in ${rel}`);
      const input = source.match(/<input\b[\s\S]*?\/>/)?.[0];
      assert.ok(input, `expected a self-closing file input in ${rel}`);
      assert.match(input, /\shidden(?=\s|\/)/);
      assert.match(input, /\stype="file"/);
    }
  }
});

test("connection mode and outbound MCP share panels use standard Neuro controls, CopyValue, and destructive confirmation", () => {
  const connection = readSrc("components/settings/ConnectionModeSettingsPanel.tsx");
  const mcpShare = readSrc("components/settings/McpShareSettingsPanel.tsx");

  assert.match(connection, /import \{ Button, CopyValue, Field, Input, Select \} from "@neuro\/ui"/);
  assert.doesNotMatch(connection, /settings-card|settings-row|settings-muted|settings-stack|saving \?/);
  assert.match(connection, /loading=\{saving\}/);
  for (const key of [
    "settings.connection.remoteUrlLabel",
    "settings.connection.serverLabelLabel",
    "settings.connection.remoteTokenLabel",
  ]) {
    assert.ok(connection.includes(`label={t("${key}")}`), key);
  }

  assert.match(mcpShare, /import \{ Button, CopyButton, Input, MultiSelect, Notice, Switch \} from "@neuro\/ui"/);
  assert.doesNotMatch(mcpShare, /<p role="alert"|style=\{\{|stdioCommand|mcp-stdio/);
  assert.match(mcpShare, /<Notice tone="danger" role="alert">\{error\}<\/Notice>/);
  assert.ok((mcpShare.match(/<CopyButton\b/g) || []).length >= 3);
  assert.match(mcpShare, /<MultiSelect\b/);
  assert.match(mcpShare, /requestAppConfirmation\(\{[\s\S]*?tone: "danger"/);
  assert.match(mcpShare, /variant="danger"/);
});

test("enforces NeuroDesign typography, non-hero headings, compact embedded empty states, and single primary CTA per context", () => {
  const foundation = readSrc("styles/foundation.css");
  assert.match(foundation, /"Bahnschrift"[\s\S]*?"Segoe UI"[\s\S]*?"PingFang SC"[\s\S]*?"Microsoft YaHei"/);
  assert.doesNotMatch(desktopStyleSource, /clamp\(1\.75rem|clamp\(1\.8rem|letter-spacing:\s*-0\.045em/);
  assert.doesNotMatch(desktopStyleSource, /rgba\(17,\s*22,\s*20|#18211d|border-radius:\s*12px|SFMono-Regular/);
  assert.match(desktopStyleSource, /\.loom-page-title \{[^}]*font-size: 0\.84375rem;[^}]*font-weight: 600;/);
  assert.match(desktopStyleSource, /\.settings-workspace__content \{[^}]*border: 1px solid var\(--loom-theme-line\);/);

  assert.match(readSrc("App.tsx"), /<ShellPageTitle title=\{t\(activeNavigation\.labelKey\)\} settings=\{isSettings\} \/>/);
  assert.match(readSrc("components/art/RegistryPanel.tsx"), /visibleTools\.length === 0 \? \(\s*<EmptyState/);
  assert.match(readSrc("components/devices/ManagedDevicesPanel.tsx"), /loading \? \(\s*<Notice role="status">/);
  assert.match(readSrc("components/devices/WallManagementPanel.tsx"), /loading && <Notice role="status">/);
  assert.doesNotMatch(readSrc("components/devices/ManagedDevicesPanel.tsx"), /<h2>/);
  assert.doesNotMatch(readSrc("components/devices/WallManagementPanel.tsx"), /<h2>/);
  assert.doesNotMatch(readSrc("components/devices/ProjectionPeersPanel.tsx"), /<h2>/);
  assert.doesNotMatch(readSrc("components/devices/ProjectionSettingsPanel.tsx"), /<h2>/);
  assert.doesNotMatch(readSrc("components/settings/capabilities/OfficialOcrCapabilityCard.tsx"), /capability-ocr-quickstart__signals/);

  for (const compactOwner of [
    "components/settings/capabilities/CapabilitySettingsEditor.tsx",
    "components/settings/CloudResourcesPanel.tsx",
    "components/settings/CloudDownloadsPanel.tsx",
    "components/security/PluginSecurityPanel.tsx",
    "components/devices/ManagedDeviceDialogs.tsx",
  ]) {
    assert.match(readSrc(compactOwner), /<EmptyState[^>]*\bcompact\b/, compactOwner);
  }

  for (const repeatedGridOwner of [
    "components/mcp/McpStorePanel.tsx",
    "components/art/ArtMarketplace.tsx",
    "components/art/ArtPublishDialog.tsx",
  ]) {
    assert.doesNotMatch(readSrc(repeatedGridOwner), /variant="primary"/, repeatedGridOwner);
  }

  assert.equal(uiTextFor("en", "shell.nav.devices"), "Devices");
  assert.equal(uiTextFor("zh-Hans", "shell.nav.devices"), "\u8bbe\u5907");
  assert.equal(uiTextFor("en", "settings.sections.capabilities"), "Capabilities");
  assert.equal(uiTextFor("zh-Hans", "settings.sections.capabilities"), "\u80fd\u529b");
  assert.equal(uiTextFor("en", "settings.capabilities.title"), "Capabilities");
  assert.equal(uiTextFor("zh-Hans", "settings.capabilities.title"), "\u80fd\u529b");
  assert.doesNotMatch(readSrc("locales/en/settingsCapabilities.ts"), /capability extension/i);

  assert.match(foundation, /\.neuro-root \{[\s\S]*?font-size: 0\.8125rem;[\s\S]*?line-height: 1\.5;/);
  assert.match(foundation, /\.neuro-root \.n-badge\.n-tone-neutral > \.n-icon \{\s*display: none;/);
  assert.doesNotMatch(desktopStyleSource, /\.loom-managed-device code[\s\S]*?--loom-theme-secondary-text/);
  assert.doesNotMatch(desktopStyleSource, /\.mcp-card__usage \{[^}]*--loom-theme-secondary-text/);
  assert.doesNotMatch(readSrc("components/devices/ProjectionPeersPanel.tsx"), /publicOnlyWarning/);
  assert.doesNotMatch(readSrc("components/devices/WallImageImport.tsx"), /limitsNotice|maxSizeBadge/);
  assert.match(
    desktopStyleSource,
    /\.loom-device-workspaces > \.n-tab-list \{\s*display: grid;\s*grid-template-columns: repeat\(4, minmax\(0, 136px\)\);/,
  );
  assert.match(foundation, /\.neuro-root input\.n-input \{\s*height: 36px;/);
  assert.match(foundation, /\.neuro-root select\.n-input \{\s*height: 36px;/);
  assert.match(desktopStyleSource, /\.mcp-hub__toolbar-actions \.mcp-hub__search \{[^}]*max-width: 260px;/);
  assert.match(
    desktopStyleSource,
    /\.n-icon-button\.loom-window-control,\s*\.n-icon-button\.loom-window-control--refresh \{[\s\S]*?width: 46px;/,
  );
  assert.doesNotMatch(readSrc("components/devices/ManagedDevicesPanel.tsx"), /loom-managed-devices__toolbar/);
  assert.match(readSrc("components/devices/WallPresentationControls.tsx"), /mode !== "running"/);
  assert.doesNotMatch(readSrc("components/devices/WallManagementPanel.tsx"), /wall-toolbar--end/);
  assert.doesNotMatch(readSrc("components/settings/AboutPanel.tsx"), /feGaussianBlur|about-otter-(?:green|yellow)-glow/);
  assert.doesNotMatch(readSrc("components/settings/CloudResourcesPanel.tsx"), />AssetLibrary</);
  assert.doesNotMatch(readSrc("components/settings/ConnectionModeSettingsPanel.tsx"), /settings-connection-actions/);
  assert.match(desktopStyleSource, /\.otter-canvas-toolbar \{[\s\S]*?align-items: center;/);
  assert.match(desktopStyleSource, /\.otter-shortcut-add-art \{\s*justify-self: start;/);
  assert.doesNotMatch(desktopStyleSource, /\.capability-evidence-grid > div \{[^}]*border:/);
});
