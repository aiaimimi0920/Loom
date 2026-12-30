import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { currentLanguage, setLanguage, uiTextFor } from "../i18n/index.ts";
import { artWorkspaceItems } from "./artHubUi.ts";
import { appSource, styleSource } from "./artHubUiContractSource.ts";

const artPanelSource = readFileSync(new URL("../components/art/ArtPanel.tsx", import.meta.url), "utf8");
const registrySource = readFileSync(new URL("../components/art/RegistryPanel.tsx", import.meta.url), "utf8");
const rowSource = readFileSync(new URL("../components/art/ArtRegistryRow.tsx", import.meta.url), "utf8");
const editDialogSource = readFileSync(new URL("../components/art/ArtEditDialog.tsx", import.meta.url), "utf8");
const editParamSource = readFileSync(new URL("../components/art/ArtEditParameter.tsx", import.meta.url), "utf8");

test("exposes one Art navigation entry with 2-tab Installed and Store symmetry and zero Security tab clutter", (context) => {
  const previousLanguage = currentLanguage();
  context.after(() => setLanguage(previousLanguage));

  assert.match(
    appSource,
    /createNavigationItem\("registry",\s*"shell\.nav\.art",\s*"registry"\)|id:\s*"registry"[\s\S]{0,80}icon:\s*"registry"/,
  );
  assert.doesNotMatch(appSource, /createNavigationItem\("frameworks"|id:\s*"frameworks"/);
  assert.doesNotMatch(artPanelSource, /PluginSecurityPanel|art-panel-security/);
  assert.match(artPanelSource, /<TabsRoot\b[^>]*\bvalue=\{activeWorkspace\}[^>]*\bonValueChange=/);
  assert.match(artPanelSource, /<TabList\b[^>]*>\s*\{artWorkspaceItems\.map\(\(item\) => \(\s*<Tab\b/);

  assert.deepEqual(
    artWorkspaceItems.map((item) => item.id),
    ["registry", "store"],
  );
  setLanguage("en");
  assert.deepEqual(
    artWorkspaceItems.map((item) => item.label),
    ["Installed", "Store"],
  );
  setLanguage("zh-Hans");
  assert.deepEqual(
    artWorkspaceItems.map((item) => item.label),
    [uiTextFor("zh-Hans", "art.workspace.registry"), uiTextFor("zh-Hans", "art.workspace.store")],
  );
  assert.match(styleSource, /\.loom-art-tabs \{\s*display: grid;\s*grid-template-columns: repeat\(2, minmax\(0, 1fr\)\);/);
});

test("removes Overview, Agents, descriptive heroes, and legacy Python compatibility cards", () => {
  assert.doesNotMatch(appSource, /createNavigationItem\("overview"|id:\s*"overview"|OverviewPanel/);
  assert.doesNotMatch(appSource, /createNavigationItem\("agents"|id:\s*"agents"|AgentsPanel/);
  assert.doesNotMatch(appSource, /art-hub__hero|Layer 2 · Art runtime|python_engine_status \/ prefetch_shader/);
  const shell = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(shell, /bootstrapPackagedFrameworks|installFrameworkPackage|\/v1\/frameworks\/install/);
});

test("renders installed Arts as single-line rows with inline Publish, exception-only MCP badges, and direct Switches", () => {
  assert.match(registrySource, /<Panel className="art-registry-list">/);
  assert.match(registrySource, /<ArtRegistryRow\b[\s\S]*?mcpServers=\{serverIndex\}/);
  assert.match(rowSource, /className="art-registry-row" data-enabled=\{enabled\}/);
  assert.match(rowSource, /<Switch[\s\S]*?checked=\{enabled\}/);
  assert.match(rowSource, /localAuthored \? \([\s\S]*?publishToolInline\(tool\)/);
  assert.doesNotMatch(registrySource + rowSource, /art\.registry\.mcpStatus\.ready/);
  assert.match(rowSource, /resolveArtMcpDependencies\(tool, mcpServers\)/);
  for (const key of [
    "art.registry.mcpStatus.credentialsRequired",
    "art.registry.mcpStatus.disabled",
    "art.registry.mcpStatus.missing",
  ]) {
    assert.ok(rowSource.includes(`t("${key}")`), key);
    assert.ok(uiTextFor("en", key).length > 0);
    assert.ok(uiTextFor("zh-Hans", key).length > 0);
  }
  assert.match(registrySource, /await uninstallArtPackage\(baseUrl, packageIdentity, \{[\s\S]*?removeUnusedMcpServers:/);
  assert.match(registrySource, /await deleteToolDefinition\(baseUrl, tool\.id\)/);
  assert.match(registrySource, /saveToolDefinition\(baseUrl, \{ \.\.\.tool, enabled: nextEnabled \}\)/);
});

test("replaces 4 checked framework checkboxes and cryptic official checkbox with zero-jitter pills and source Select", () => {
  const filterSource = readFileSync(new URL("../components/art/FrameworkFilter.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(filterSource, /<Checkbox\b/);
  assert.match(filterSource, /unified-secret-field__pill/);
  assert.doesNotMatch(artPanelSource, /loom-art-official/);
  assert.match(artPanelSource, /className="loom-art-source-select"/);
});

test("Art editor is de-boxed and shares UnifiedSecretField for hosted-account secret references", () => {
  assert.doesNotMatch(editDialogSource + editParamSource, /<Panel\b|art\.edit\.param\.savedToArt/);
  assert.match(editParamSource, /UnifiedSecretField/);
  assert.match(appSource, /resolveHostedSecret/);
  assert.match(editDialogSource, /loading=\{busyAction === "update"\}/);
  assert.match(editDialogSource, /loading=\{busyAction === "save"\}/);
  assert.match(styleSource, /\.n-dialog\.art-edit-dialog \{[\s\S]*?width: min\(560px, calc\(100vw - 32px\)\);/);
  assert.match(styleSource, /\.art-edit-dialog__scroll \{[\s\S]*?min-height: 0;[\s\S]*?overflow-y: auto;/);
});

test("keeps the Art store compact and warns before installing unverified packages", () => {
  const storeSource = readFileSync(new URL("../components/art/ArtMarketplace.tsx", import.meta.url), "utf8");
  assert.match(storeSource, /filterArtStoreEntries\(/);
  assert.match(storeSource, /art\.official !== true &&\s*!\(await requestAppConfirmation/);
  assert.match(storeSource, /title: t\("art\.store\.unverifiedConfirm\.title"\)/);
  assert.match(storeSource, /tone: "warning"/);
  assert.doesNotMatch(storeSource, /window\.confirm|globalThis\.confirm|art\.store\.badge\.unverified/);
  assert.match(storeSource, /loading=\{installing\}/);
});

test("registry edit reads cannot redirect another session's settings mutation", () => {
  assert.match(registrySource, /const editLoadVersion = useRef\(0\)/);
  assert.match(registrySource, /const version = \+\+editLoadVersion\.current/);
  assert.equal((registrySource.match(/editLoadVersion\.current \+= 1/g) ?? []).length, 2);
  assert.match(registrySource, /await autoUpdateArts\(baseUrl\);\s*if \(version !== editLoadVersion\.current\) return;/);
  assert.match(registrySource, /if \(version === editLoadVersion\.current\) setArtManagement\(management\)/);
  assert.match(registrySource, /finally \{\s*if \(version === editLoadVersion\.current\) setArtManagementLoading\(false\)/);
});

test("uses one accessible in-app confirmation dialog for destructive and risky actions", () => {
  assert.match(appSource, /function requestAppConfirmation\(/);
  assert.match(appSource, /function AppConfirmViewport\(\)/);
  assert.match(appSource, /<ConfirmDialog open title=\{active\.title\} description=\{active\.message\}/);
});
