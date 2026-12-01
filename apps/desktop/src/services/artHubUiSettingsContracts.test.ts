import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { appSource, styleSource } from "./artHubUiContractSource.ts";

const uiStyles = readFileSync(new URL(import.meta.resolve("@neuro/ui/styles.css")), "utf8");

test("renders 2-row top Settings navigation, fixed-size Loom/Otter switcher, unified Account workspace, and single-panel category sheets", () => {
  assert.match(appSource, /type SettingsAppId = "loom" \| "hook"/);
  assert.match(
    appSource,
    /type SettingsSectionId = "general" \| "shortcuts" \| "mcp" \| "art-store" \| "capabilities" \| "network" \| "cache" \| "about"/,
  );
  assert.match(appSource, /function SettingsNavigationProvider\(/);
  assert.match(appSource, /function SettingsCategoryTabs\(/);
  assert.match(appSource, /function SettingsSubheaderBar\(/);
  assert.match(appSource, /function SettingsAppSwitcher\(/);
  assert.match(appSource, /function SettingsSearch\(/);
  assert.match(appSource, /function ShellPageTitle\(/);
  assert.match(appSource, /function AccountWorkspacePanel\(/);
  assert.match(appSource, /<TabList className="loom-settings-tabs" label=\{t\("settings\.page\.categoriesAria"\)\}/);
  assert.match(appSource, /<TabList className="settings-app-tabs" label=\{t\("settings\.page\.appTabsAria"\)\}/);
  assert.match(appSource, /value="loom"[\s\S]*?navigation\.selectSettingsApp\("loom"\)/);
  assert.match(appSource, /value="hook"[\s\S]*?navigation\.selectSettingsApp\("hook"\)/);
  assert.match(appSource, /<TabPanel value=\{activeCategory\} className=\{contentClassName\}>/);
  const appShellTsx = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(appShellTsx, /DevicesNavigationProvider/);
  assert.doesNotMatch(appShellTsx, /!railCollapsed \? <SettingsCategoryTabs \/>/);
  assert.match(appShellTsx, /<SettingsNavigationProvider>\s*<main className=\{shellClassName\}>/);
  assert.match(appShellTsx, /isSettings \? <SettingsSubheaderBar \/> : null/);
  assert.match(appSource, /rail-account-button/);
  const loomSections = readFileSync(new URL("../components/settings/LoomSettingsSections.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(loomSections, /AccountSettingsPanel|NAccountSettingsPanel/);
  assert.match(appSource, /<AboutPanel[\s\S]*?app="loom"/);
  assert.match(appSource, /<AboutPanel[\s\S]*?app="hook"/);
  assert.match(appSource, /activeCategory === "shortcuts"[\s\S]*?<OtterShortcutSettings/);
  assert.doesNotMatch(appSource, /SettingsAccordionSection|id="bindings"/);
  assert.match(appSource, /isSettings \|\| isAccount[\s\S]*?app-titlebar__back/);
  assert.doesNotMatch(appSource, /settings-subnav|legacy-settings-grid|settings-card--wide|settings-page__save/);
  assert.match(
    styleSource,
    /\.workspace-panel,\s*\.workspace-scroll\s*\{[^}]*background: var\(--loom-theme-surface\);/,
  );
  assert.match(styleSource, /\.settings-workspace__content \{[\s\S]*?border: 1px solid var\(--loom-theme-line\);[\s\S]*?background: var\(--loom-theme-panel\);/);
  assert.match(styleSource, /\.neuro-root \.settings-app-tabs \{[\s\S]*?grid-template-columns: repeat\(2, 68px\);/);
  assert.match(styleSource, /\.neuro-root \.settings-app-tabs > \.n-tab \{[\s\S]*?border: 1px solid transparent;[\s\S]*?font-weight: 500;/);
  assert.match(styleSource, /\.neuro-root \.loom-settings-tabs > \.n-tab \{[\s\S]*?border: 1px solid transparent;[\s\S]*?font-weight: 500;/);
  assert.doesNotMatch(
    styleSource,
    /\.settings-app-tab--active|\.settings-section__trigger|\.otter-shortcut-group__trigger/,
  );
});

test("shows streamlined 3-row About and diagnostic log content for Loom and Otter", () => {
  assert.match(appSource, /<strong>\{t\("settings\.about\.version"\)\}<\/strong>/);
  assert.match(appSource, /\{t\("settings\.about\.checkUpdateBtn"\)\}/);
  assert.match(appSource, /\$\{repositoryUrl\}\/releases\/latest/);
  assert.match(appSource, /<strong>\{t\("settings\.about\.openSourceRepo"\)\}<\/strong>/);
  assert.match(appSource, /diagnostics\.commitShort\.slice\(0, 6\)/);
  assert.match(appSource, /open_external_url/);
  assert.match(appSource, /(?:^|["'`])https:\/\/github\.com\/aiaimimi0920\/Otter(?:["'`]|$)/);
  assert.match(appSource, /<strong>\{t\("settings\.about\.runtimeLog"\)\}<\/strong>/);
  assert.match(appSource, /<option value="info">\{t\("settings\.about\.logStandard"\)\}<\/option>/);
  assert.match(appSource, /<option value="debug">\{t\("settings\.about\.logDebug"\)\}<\/option>/);
  assert.match(appSource, /\{t\("settings\.about\.openLogDir"\)\}/);
  assert.match(appSource, /resolve_application_diagnostics/);
  assert.match(appSource, /open_application_log_location/);
  assert.match(appSource, /loom_log_level/);
  assert.match(appSource, /hook_log_level/);
  assert.doesNotMatch(appSource, /Telegram|\u8d5e\u52a9/);
  assert.match(styleSource, /\.about-panel__group \{[\s\S]*?border: 0;[\s\S]*?background: transparent;/);
  assert.match(styleSource, /\.about-panel__commit \{[\s\S]*?color: var\(--loom-theme-accent-text\);/);
  assert.match(appSource, /className="about-panel__repository-link"/);
  assert.match(uiStyles, /\.n-input\s*\{[^}]*background: var\(--n-control\);[^}]*color: var\(--n-text\);/);
  assert.match(appSource, /<Select[\s\S]*?className="about-panel__log-level"/);
  assert.match(styleSource, /\.workspace-scroll--settings \{[\s\S]*?scrollbar-gutter: stable;/);
});

test("shared settings use standard controls without inheriting legacy skins", () => {
  const source = (name: string) => readFileSync(new URL(`../components/settings/${name}.tsx`, import.meta.url), "utf8");
  const panels = source("SettingsPanels"),
    about = source("AboutPanel"),
    otterGen = source("OtterGeneralSettingsPanel");
  assert.doesNotMatch(panels + about + otterGen, /<(?:button|input|select)\b|studio-input|ghost-button/);
  assert.equal((panels.match(/<Switch\b/g) || []).length, 3);
  assert.equal((panels.match(/<Select\b/g) || []).length, 11);
  assert.match(
    panels,
    /<Switch[^>]*aria-label=\{t\("settings\.artStore\.officialOnlyAria"\)\}[\s\S]*?checked=\{value\.official_only\}/,
  );
  assert.match(panels, /disabled=\{trustPolicyBusy\}/);
  assert.match(about, /disabled=\{!diagnostics\.logDir && !diagnostics\.logFileExists\}/);
  const foundation = readFileSync(new URL("../styles/foundation.css", import.meta.url), "utf8");
  assert.doesNotMatch(foundation, /studio-input|:is\([^)]*\binput\b|:not\([^)]*\.n-input/);
  assert.match(foundation, /\.neuro-root\s*\{[^}]*--loom-theme-control: var\(--n-control\);/);
});

test("settings navigation and shortcut dialogs use the standard runtime without replacing key capture", () => {
  const source = (name: string) => readFileSync(new URL(`../components/settings/${name}.tsx`, import.meta.url), "utf8");
  const panel = source("SettingsPanel"),
    dialogs = source("SettingsShortcutDialogs"),
    groups = source("OtterShortcutSettings"),
    slots = source("ShortcutSlotsEditor");
  assert.doesNotMatch(panel + dialogs + groups, /<(?:button|input|select)\b|createPortal|framework-dialog|autoFocus/);
  assert.equal((dialogs.match(/<Dialog\b/g) || []).length, 2);
  assert.equal((slots.match(/<button\b/g) || []).length, 1);
  assert.match(slots, /onKeyDown=\{event => onCapture\(event, slot\)\}/);
  assert.match(slots, /<Checkbox key=\{modifier\}/);
  assert.match(dialogs, /event\.target\.closest\("\.shortcut-capture-field"\)/);
  assert.match(dialogs, /onEscapeKeyDown=\{captureEscape\}/);
  assert.doesNotMatch(slots, /autoFocus|addEventListener/);
});

test("uses the dark Settings visual baseline for Art and Otter Sync without changing their content", () => {
  assert.match(appSource, /workspace-panel workspace-panel--tooling/);
  assert.match(appSource, /<ShellPageTitle title=\{t\(activeNavigation\.labelKey\)\} settings=\{isSettings\} \/>/);
  assert.match(appSource, /workspace-scroll workspace-scroll--tooling/);
  assert.match(uiStyles, /\.neuro-root\s*\{[^}]*--n-panel: #0e1218;/);
  assert.match(styleSource, /\.neuro-root\s*\{[^}]*--loom-theme-panel: var\(--n-panel\);/);
  assert.match(styleSource, /\.workspace-panel--tooling,[\s\S]*?var\(--loom-theme-surface\)/);
  assert.match(styleSource, /\.art-hub__surface \{[\s\S]*?border: 0;[\s\S]*?background: transparent;/);
  assert.doesNotMatch(styleSource, /\.art-(?:registry|store)-card(?:--(?:enabled|disabled))?\s*\{/);
  assert.match(uiStyles, /\.n-dialog\s*\{[^}]*background: var\(--n-panel\)/);
  const renameSource = readFileSync(
    new URL("../components/otter/OtterCanvasRenameDialog.tsx", import.meta.url),
    "utf8",
  );
  assert.match(renameSource, /<Dialog\b[\s\S]*?\btitle=/);
  assert.doesNotMatch(styleSource, /\.otter-canvas-rename-(?:dialog|backdrop)/);
  assert.match(styleSource, /\.otter-canvas-thumbnail \{[^}]*display: grid;[^}]*min-width: 0;/);
  assert.match(styleSource, /\.otter-canvas-surface \{[\s\S]*?overflow: hidden;/);
});

test("provides independent proxy settings for Loom and Otter", () => {
  assert.match(appSource, /activeCategory === "network"[\s\S]*?appName="Loom"/);
  assert.match(appSource, /activeCategory === "network"[\s\S]*?appName="Otter"/);
  assert.match(appSource, /function NetworkSettingsPanel\(/);
  assert.match(appSource, /appName="Loom"[\s\S]*?value=\{draft\.network\.loom\}/);
  assert.match(appSource, /appName="Otter"[\s\S]*?value=\{draft\.network\.hook\}/);
  assert.match(appSource, /<option value="system">\{t\("settings\.network\.proxySystem"\)\}<\/option>/);
  assert.match(appSource, /<option value="custom">\{t\("settings\.network\.proxyCustom"\)\}<\/option>/);
  assert.match(appSource, /<option value="disabled">\{t\("settings\.network\.proxyDisabled"\)\}<\/option>/);
  assert.match(appSource, /value\.mode === "custom"/);
  assert.match(appSource, /<option value="http">http:\/\/<\/option>/);
  assert.match(appSource, /<option value="https">https:\/\/<\/option>/);
  assert.match(appSource, /<option value="socks5">socks5:\/\/<\/option>/);
  assert.match(appSource, /placeholder="127\.0\.0\.1:7890"/);
  assert.match(appSource, /const updateNetworkDraft[\s\S]*?\[app\]: \{ \.\.\.current\.network\[app\], \.\.\.patch \}/);
  assert.match(
    styleSource,
    /\.settings-network-panel,[\s\S]*?\.settings-general-panel,[\s\S]*?\.settings-mcp-panel,[\s\S]*?\.settings-art-store-panel \{[\s\S]*?border: 0;[\s\S]*?background: transparent;/,
  );
  assert.match(styleSource, /\.settings-network-row \{[\s\S]*?grid-template-columns:/);
});

test("provides aligned general settings for Loom and Otter with Otter target device selector and full-screen DND", () => {
  assert.match(appSource, /id="general"[\s\S]*?appName="loom"/);
  assert.match(appSource, /activeCategory === "general"[\s\S]*?<OtterGeneralSettingsPanel/);
  assert.match(appSource, /function GeneralSettingsPanel\(/);
  assert.match(appSource, /function OtterGeneralSettingsPanel\(/);
  assert.match(appSource, /<option value="all">\{t\("settings\.otterTarget\.allDevices"\)\}<\/option>/);
  assert.match(appSource, /settings\.otterGeneral\.fullscreenDndTitle/);
  assert.match(
    appSource,
    /appName="loom"[\s\S]*?language: draft\.general\.language[\s\S]*?theme: draft\.general\.theme[\s\S]*?closeToTray: draft\.general\.minimize_to_tray/,
  );
  assert.match(appSource, /DISPLAY_LANGUAGES\.map/);
  assert.match(appSource, /displayLanguageName\(lang\)/);
  assert.match(appSource, /parsePersistedDisplayLanguage\(value\.language\)/);
  assert.match(appSource, /setLanguage\(nextLanguage\)/);
  assert.match(appSource, /const updateOtterGeneralDraft[\s\S]*?hook_general:/);
  assert.doesNotMatch(appSource, /id="window"/);
  assert.match(styleSource, /\.settings-general-toggle \{[\s\S]*?justify-self: end;/);
  assert.match(appSource, /applyLoomGeneralSettings\(draft\.general\)/);
  assert.match(appSource, /invoke\("apply_loom_general_settings"/);
  assert.match(styleSource, /:root\[data-loom-theme="light"\]/);
});

test("exposes Inbound MCP and HTTP-only Outbound MCP with 4 capability/risk scopes", () => {
  assert.doesNotMatch(appSource, /id="system"|\u7cfb\u7edf\u4e0e\u6570\u636e/);
  assert.doesNotMatch(appSource, /toggleAutostart|setArtLoomCompatAutostart/);
  assert.match(appSource, /activeCategory === "mcp"[\s\S]*?<McpSettingsPanel[\s\S]*?<McpShareSettingsPanel/);
  assert.match(appSource, /function McpSettingsPanel\(/);
  assert.match(appSource, /settings\.mcp\.timeoutAria/);
  assert.match(appSource, /settings\.mcp\.memoryLimitAria/);
  assert.match(appSource, /settings\.mcpShare\.scopeGroup\.tools/);
  assert.match(appSource, /settings\.mcpShare\.scopeGroup\.screenRead/);
  assert.match(appSource, /settings\.mcpShare\.scopeGroup\.screenPush/);
  assert.match(appSource, /settings\.mcpShare\.scopeGroup\.devices/);
  assert.match(appSource, /settings\.mcpShare\.copyJson/);
  assert.match(appSource, /settings\.mcpShare\.copyForAi/);
  assert.match(appSource, /activeCategory === "art-store"[\s\S]*?<ArtStoreSettingsPanel/);
  assert.match(appSource, /function ArtStoreSettingsPanel\(/);
  assert.match(appSource, /settings\.artStore\.autoUpdateAria/);
  assert.match(appSource, /settings\.artStore\.officialOnlyAria/);
  assert.match(appSource, /settings\.artStore\.trustPolicyAria/);
  assert.match(appSource, /setPluginTrustPolicy\(snapshot\.baseUrl, policy\)/);
  assert.match(styleSource, /\.settings-mcp-panel/);
  assert.match(styleSource, /\.settings-art-store-panel/);
});

test("streamlines Loom and Otter cache settings to single-line inline usage + policy + clear rows", () => {
  assert.match(appSource, /activeCategory === "cache"[\s\S]*?<LoomCacheSettingsPanel/);
  assert.doesNotMatch(appSource, /id="engine"|draft\.engine/);
  assert.match(appSource, /function LoomCacheSettingsPanel\(/);
  assert.match(appSource, /get_loom_cache_snapshot/);
  assert.match(appSource, /apply_loom_cache_settings/);
  assert.match(appSource, /clear_loom_cache/);
  assert.match(appSource, /loomCachePreferencesForRuntime\(saved\.loom_cache\)/);
  assert.match(appSource, /settings\.cache\.loomLocalLabel/);
  assert.match(appSource, /settings\.cache\.autoCleanLabel/);
  assert.match(appSource, /activeCategory === "cache"[\s\S]*?<OtterCacheSettingsPanel/);
  assert.match(appSource, /function OtterCacheSettingsPanel\(/);
  assert.match(appSource, /get_otter_cache_snapshot/);
  assert.match(appSource, /clear_otter_cache/);
  assert.match(appSource, /wait_for_otter_cache_settings/);
  assert.match(appSource, /otterCachePreferencesForRuntime\(saved\.hook_cache\)/);
  assert.match(appSource, /settings\.cache\.clearTempTitle/);
  assert.match(appSource, /settings\.cache\.clearRecycleBinTitle/);
  assert.equal((appSource.match(/\[7, 30, 0\]/g) || []).length, 2);
  assert.match(styleSource, /\.otter-cache-settings \{[\s\S]*?display: flex;/);
  assert.match(styleSource, /\.otter-cache-group \{[\s\S]*?border: 0;[\s\S]*?background: transparent;/);
});

test("auto-saves Loom fields and Otter shortcuts without a manual save action", () => {
  assert.match(appSource, /draftRef\.current = next;\s*pendingSettingsRef\.current = next/);
  assert.match(appSource, /window\.setTimeout\(\(\) => \{[\s\S]*?void flushSettingsQueue\(\);[\s\S]*?\}, 360\)/);
  assert.match(appSource, /while \(pendingSettingsRef\.current\)/);
  assert.match(appSource, /await saveLoomSettings\(baseUrl, nextSettings\)/);
  assert.match(appSource, /const updateShortcutDraft[\s\S]*?shortcuts: Object\.fromEntries\(nextShortcuts\.map/);
  assert.doesNotMatch(appSource, /saveSettingsDraft|saveShortcutDraft|\u4fdd\u5b58\u517c\u5bb9\u8bbe\u7f6e/);
});

test("renders complete 5-domain 2-column Otter shortcut catalog with filter tabs and inline keycap editing", () => {
  assert.match(appSource, /OTTER_UNIFIED_SHORTCUTS/);
  assert.match(appSource, /createCatalogItem\("tool-brush", "annotate"/);
  assert.match(appSource, /createCatalogItem\("tool-mosaic", "annotate"/);
  assert.match(appSource, /createCatalogItem\("tool-magnifier", "annotate"/);
  assert.match(appSource, /createCatalogItem\("transform-select", "edit"/);
  assert.match(appSource, /createCatalogItem\("transform-move", "edit"/);
  assert.match(appSource, /createCatalogItem\("transform-rotate", "edit"/);
  assert.match(appSource, /createCatalogItem\("transform-scale", "edit"/);
  assert.match(appSource, /<TabList className="otter-shortcut-filter-tabs"/);
  assert.match(appSource, /className="otter-shortcut-grid"/);
  assert.match(appSource, /function ShortcutKeySequence\(/);
  assert.match(appSource, /<Dialog\s+title=\{t\("settings\.shortcuts\.editDialogTitle"\)\}/);
  assert.match(appSource, /type ShortcutSlot = 0 \| 1 \| 2/);
  assert.match(appSource, /keys: \[keys\[0\] \|\| "", keys\[1\] \|\| "", keys\[2\] \|\| ""\]/);
  assert.match(appSource, /value\.slotCount < (?:3|maxSlots)[\s\S]*?settings\.shortcuts\.addSecondary/);
  assert.match(appSource, /slotCount: \(value\.slotCount \+ 1\) as 2 \| 3/);
  assert.match(appSource, /removeShortcutSlot\(value\.keys, slot\)/);
  assert.match(appSource, /onCapture=\{handleShortcutCapture\}/);
  assert.match(appSource, /onKeyDown=\{event => onCapture\(event, slot\)\}/);
  assert.match(appSource, /updateShortcutDraft\(shortcutEditor\.item\.sourceId, shortcutEditor\.item\.label, keys\)/);
  assert.match(appSource, /settings\.shortcuts\.duplicateInAction/);
  assert.match(appSource, /shortcutContextsOverlap\(candidateContexts, item\.contexts\)/);
  assert.match(appSource, /conflictFamily: "contextual-cancel-delete"/);
  assert.match(appSource, /gestureAction: "drag"/);
  assert.match(appSource, /shortcut-gesture-picker/);
  assert.match(appSource, /toggleGestureShortcutModifier/);
  assert.match(appSource, /settings\.shortcuts\.bindArtShort/);
  assert.match(appSource, /<Dialog\s+title=\{t\("settings\.shortcuts\.artDialogTitle"\)\}/);
  assert.match(appSource, /<ShortcutSlotsEditor\s+value=\{quickBindingEditor\}/);
  assert.match(appSource, /availableArtTools\.map/);
  assert.match(appSource, /quick_bindings: current\.quick_bindings\.some/);
  assert.match(styleSource, /\.otter-shortcut-grid \{[\s\S]*?grid-template-columns: repeat\(2, minmax\(0, 1fr\)\);/);
  assert.match(styleSource, /\.shortcut-gesture-picker \{/);
  assert.match(styleSource, /\.shortcut-add-secondary \{/);
});
