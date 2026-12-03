import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { uiTextFor } from "../i18n/index.ts";
import { artWorkspaceItems, nextArtWorkspaceIndex } from "./artHubUi.ts";
import { appSource, styleSource } from "./artHubUiContractSource.ts";

test("opens local Art creation in a compact accessible dialog", () => {
  const dialog = readFileSync(new URL("../components/art/ArtCreationDialog.tsx", import.meta.url), "utf8");
  assert.match(appSource, /const \[createDialogOpen, setCreateDialogOpen\] = useState\(false\)/);
  assert.match(dialog, /from "@neuro\/ui"/);
  assert.match(dialog, /<Dialog\s+open=\{open\}\s+title=\{t\("art\.action\.createArt"\)\}\s+busy=\{busy\}/);
  assert.equal(uiTextFor("en", "art.action.createArt"), "Create Art");
  assert.ok(uiTextFor("zh-Hans", "art.action.createArt").length > 0);
  assert.match(dialog, /if \(!next\) onClose\(\)/);
  assert.doesNotMatch(dialog, /addEventListener|querySelectorAll|framework-dialog-backdrop|setTimeout/);
  assert.match(appSource, /<ArtCreationDialog[\s\S]*?<AddArtWizard/);
  assert.match(appSource, /await createAuthoredArtPackage\([\s\S]*?authored\.tool/);
  assert.match(
    styleSource,
    /\.n-dialog\.loom-art-create-dialog \{[\s\S]*?width: min\(680px, calc\(100vw - 32px\)\);[\s\S]*?height: min\(600px, calc\(100dvh - 32px\)\);/,
  );
  assert.match(
    styleSource,
    /\.art-creator-panel__scroll \{[\s\S]*?min-height: 0;[\s\S]*?overflow-y: auto;[\s\S]*?scrollbar-width: thin;/,
  );
});

test("routes saved Otter workflows through the prefilled workflow Art creator", () => {
  assert.match(
    appSource,
    /const \[pendingArtCreationRequest, setPendingArtCreationRequest\] = useState<ArtCreationRequest \| null>\(null\)/,
  );
  assert.match(
    appSource,
    /mode: "workflow",[\s\S]*?repositoryName: request\.tool\.id,[\s\S]*?workflowId: request\.workflowId,[\s\S]*?templateTool: request\.tool/,
  );
  assert.match(appSource, /setActiveSection\("registry"\)/);
  assert.match(appSource, /initialRequest=\{createRequest\}/);
  assert.match(appSource, /authored\.tool\.params = draft\.paramPorts\.map\(toolParamFromDraft\)/);
  assert.match(appSource, /const workflowBindings = workflowBindingsFromDraft\(draft\)/);
});

test("binds public workflow Art params to internal node params and preview policy", () => {
  assert.match(appSource, /getWorkflowBundle\(baseUrl, workflowId\.trim\(\)\)/);
  assert.match(appSource, /collectWorkflowParamBindingCandidates\(workflow, tools\)/);
  assert.match(appSource, /collectWorkflowPreviewNodeOptions\(workflowGraph, tools\)/);
  assert.match(appSource, /<RadioGroup\s+label=\{t\("art\.wizard\.preview\.previewNode"\)\}\s+name=\{name\}/);
  assert.match(appSource, /<CheckboxGroup\s+label=\{t\("art\.wizard\.preview\.requiredNodes"\)\}/);
  assert.match(appSource, /<MultiSelect\s+label=\{t\("art\.wizard\.preview\.requiredNodes"\)\}/);
});

test("uses four concise Art creator categories with auto-derived slug, collapsed cURL, and auto MCP discovery", () => {
  const wizard = readFileSync(new URL("../components/art/AddArtWizard.tsx", import.meta.url), "utf8");
  const cloudFields = readFileSync(new URL("../components/art/CloudArtRequestFields.tsx", import.meta.url), "utf8");
  assert.match(wizard, /<TabsRoot\s+className="add-art-wizard"\s+value=\{mode\}/);
  assert.match(wizard, /<TabList label=\{t\("art\.wizard\.modeTabsAria"\)\} className="loom-art-mode-tabs">/);
  for (const mode of ["cloud_api", "mcp", "process", "workflow"]) {
    assert.match(wizard, new RegExp(`mode === "${mode}" \\?\\s*(?:\\(\\s*)?<`));
  }
  assert.doesNotMatch(wizard, /art\.wizard\.field\.repositoryName|selectedMode\.subtitle/);
  assert.match(cloudFields, /showCurlImport/);
  assert.match(wizard, /<Disclosure\s+className="art-creator-ports"/);
  assert.doesNotMatch(
    wizard,
    /<(?:input|textarea|select|button|details)\b|studio-input|ghost-button|signal-button|art-mode-card/,
  );
  assert.match(
    wizard,
    /<Button\s+variant="primary"\s+loading=\{busy\}\s+type="submit"\s+disabled=\{busy \|\| Boolean\(sourceBusyAction\) \|\| !selectedFrameworkReady\}/,
  );
});

test("opens an accessible framework management dialog with version and package update actions", () => {
  const dialog = readFileSync(new URL("../components/art/FrameworkManagementDialog.tsx", import.meta.url), "utf8");
  assert.match(dialog, /from "@neuro\/ui"/);
  assert.match(dialog, /<Dialog\s+open=\{open\}\s+title=\{t\("art\.action\.manageFrameworks"\)\}/);
  assert.match(
    dialog,
    /<DataTable\s+label=\{t\("art\.framework\.tableLabel"\)\}\s+rows=\{frameworks\}\s+getRowKey=\{frameworkIdentity\}/,
  );
  assert.match(appSource, /upgradeFrameworkPackage\(baseUrl, frameworkIdentity\(framework\), zipBase64\)/);
  assert.match(styleSource, /\.n-dialog\.loom-framework-dialog \{[\s\S]*?overflow: hidden;/);
});

test("moves 2-tab Art workspace focus with arrow, Home, and End keys", () => {
  const count = artWorkspaceItems.length;
  assert.equal(count, 2);
  assert.equal(nextArtWorkspaceIndex("ArrowRight", 1, count), 0);
  assert.equal(nextArtWorkspaceIndex("ArrowLeft", 0, count), 1);
  assert.equal(nextArtWorkspaceIndex("Home", 1, count), 0);
  assert.equal(nextArtWorkspaceIndex("End", 0, count), 1);
  assert.equal(nextArtWorkspaceIndex("Enter", 1, count), null);
  assert.equal(nextArtWorkspaceIndex("ArrowRight", 0, 0), null);
});

test("keeps standard creator layout free from legacy shrink-to-content and decorative skins", () => {
  const legacy = readFileSync(new URL("../styles/workflow-studio.css", import.meta.url), "utf8");
  assert.doesNotMatch(legacy, /\.add-art-wizard\b/);
  const styles = readFileSync(new URL("../styles/art-wizard.css", import.meta.url), "utf8");
  assert.match(
    styles,
    /\.art-create-dialog__scroll,\s*\.add-art-wizard,\s*\.art-creator-panel \{[\s\S]*?display: flex;[\s\S]*?min-height: 0;[\s\S]*?overflow: hidden;/,
  );
  assert.doesNotMatch(styles, /align-self: start|::before|radial-gradient|(?:background|border-radius|box-shadow)\s*:/);
});
