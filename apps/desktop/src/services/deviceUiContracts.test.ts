import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const source = (file: string) => readFileSync(new URL(`../components/${file}`, import.meta.url), "utf8");
const workspace = source("devices/DeviceManagementPanel.tsx");
const canvas = source("devices/VirtualScreenCanvas.tsx");
const drawer = source("devices/VirtualScreenInspectorDrawer.tsx");
const contentDialog = source("devices/WallContentControlDialog.tsx");
const panel = source("devices/ManagedDevicesPanel.tsx");
const dialogs = source("devices/ManagedDeviceDialogs.tsx");
const controller = source("devices/useManagedDevicesController.ts");
const credentials = source("security/CredentialFieldDialog.tsx");
const security = source("security/PluginSecurityPanel.tsx");

test("devices workspace unifies device tree and virtual screens while moving secondary settings into modals", () => {
  assert.match(workspace, /className="vs-workbench-root"/);
  assert.match(workspace, /<VirtualScreenCanvas/);
  assert.match(workspace, /<VirtualScreenInspectorDrawer/);
  assert.match(workspace, /<WallContentControlDialog/);
  assert.match(workspace, /<OtterConnectionDialog[\s\S]*?open=\{policyOpen\}/);
  assert.match(workspace, /<ProjectionPeersPanel[\s\S]*?key=\{props\.baseUrl \+ String\(props\.online\)\}/);
  assert.match(workspace, /<ProjectionSettingsPanel key=\{props\.baseUrl \+ String\(props\.online\)\}/);
  assert.match(workspace, /tf\("devices\.managed\.approveWithCount", \{ count: totalPendingCount \}\)/);
  assert.doesNotMatch(workspace, /t\("devices\.tabs\.projection"\)/);
  assert.match(workspace, /label=\{t\("devices\.virtualScreen\.partitionSnap"\)\}/);
  assert.doesNotMatch(workspace, /<button|device-workspace-tabs|[\u4e00-\u9fff]/);
});

test("device tree, virtual screen canvas and drawers consume standard components without parallel control skins", () => {
  for (const text of [workspace, canvas, drawer, contentDialog, panel, dialogs, credentials]) {
    assert.match(text, /from "@neuro\/ui"/);
    assert.doesNotMatch(
      text,
      /<(?:button|input|select|textarea)\b|createPortal|framework-dialog|studio-input|ghost-button|signal-button/,
    );
    assert.doesNotMatch(text, /addEventListener|document\.body|setTimeout|autoFocus/);
    assert.doesNotMatch(text, /[\u4e00-\u9fff]/);
  }
  assert.match(panel, /className="vs-device-tree__groups"/);
  assert.match(panel, /aria-pressed=\{selected\}/);
  assert.match(panel, /computePhysicalScreenClaims\(endpoint, allLayouts\)/);
  assert.match(panel, /target\?\.isConnected && !target\.closest\("\[hidden\], \[inert\]"\)/);
  assert.match(canvas, /projectWorldRectToScreen/);
  assert.match(controller, /groupManagedDevices\(devices\)/);
  assert.match(controller, /deduplicatePendingDevices\(response\.pending \?\? \[\]\)/);
  assert.match(controller, /findManagedDeviceGroup\(devices, device\.id\)/);
  assert.doesNotMatch(controller, /[\u4e00-\u9fff]/);
});

test("pending approval uses stable flat checkboxes up to six devices and searchable dropdown beyond that", () => {
  assert.match(dialogs, /pending\.length > 6 \? \(\s*<MultiSelect/);
  assert.match(dialogs, /values=\{selectedPendingIds\}\s+onValuesChange=\{setSelectedPendingIds\}/);
  assert.match(dialogs, /aria-label=\{t\("devices\.managed\.dialog\.pendingLabel"\)\}/);
  assert.match(dialogs, /<Checkbox\s+key=\{device\.id\}/);
  assert.match(dialogs, /checked=\{checked\}\s+disabled=\{busy\}/);
  assert.match(
    dialogs,
    /setSelectedPendingIds\(\(ids\) =>\s*checked \? ids\.filter\(\(id\) => id !== device\.id\) : \[\.\.\.ids, device\.id\],?\s*\)/,
  );
  assert.doesNotMatch(dialogs, /device-request-row--selected/);
});

test("device mutations retain trimming, sequential approvals, local-host protection and polling cleanup", () => {
  assert.match(controller, /const name = editingDevice\.name\.trim\(\)/);
  assert.match(controller, /const address = editingDevice\.address\.trim\(\)/);
  assert.doesNotMatch(controller, /addManagedDevice|submitDevice|draftName/);
  assert.doesNotMatch(dialogs, /\u6dfb\u52a0\u8bbe\u5907|submitDevice|addName|editDialog\.kindLabel|editDialog\.addressLabel/);
  assert.match(dialogs, /className="loom-device-dialog loom-device-compact-dialog"/);
  assert.match(
    controller,
    /for \(const deviceId of selectedPendingIds\) \{\s*response = await approveManagedDevice\(baseUrl, deviceId\)/,
  );
  assert.match(controller, /if \(!editingDevice \|\| editingDevice\.isLocal\) return/);
  assert.match(controller, /enabled: editingDevice\.enabled \?\? true/);
  assert.match(controller, /window\.setInterval\(\(\) => void refreshDevices\(true\), 4000\)/);
  assert.match(controller, /window\.clearInterval\(timer\)/);
  assert.match(controller, /if \(!accepted \|\| version !== generation\.current\) return/);
  assert.match(dialogs, /onClick=\{\(\) => void removeDevice\(editingDevice\)\}/);
  assert.match(dialogs, /loading=\{busyId === "approve-selected"\}/);
});

test("credential modal preserves typed draft conversion and delegates focus and busy lifecycle", () => {
  assert.match(credentials, /busy=\{busy\}\s+initialFocusRef=\{nameInput\}/);
  assert.match(credentials, /valueType: event\.target\.value as LoomCredentialValueType, value: ""/);
  assert.match(credentials, /draft\.valueType === "boolean"/);
  assert.match(credentials, /draft\.valueType === "json"/);
  assert.match(credentials, /step=\{draft\.valueType === "integer" \? 1 : "any"\}/);
  assert.match(credentials, /disabled=\{busy \|\| !draft\.name\.trim\(\) \|\| !draft\.value\}/);
  assert.match(credentials, /fallbackFocusRef\?\.current \?\? null/);
  assert.match(credentials, /returnFocusRef=\{returnFocusRef\}/);
  const list = source("security/CredentialFieldList.tsx");
  assert.match(list, /returnFocus\.current = event\.currentTarget;\s*onEdit\(credential\)/);
  assert.match(security, /returnFocus=\{credentialReturnFocus\}/);
  assert.match(security, /onEdit=\{\(credential\) => void openCredential\(credential\)\}/);
  assert.equal(security.match(/await load\(\);\s*setCredentialDraft\(null\)/g)?.length, 2);
});

test("daemon identity changes invalidate late reads, writes and approvals without cancelling issued operations", () => {
  assert.match(controller, /const generation = useRef\(0\)/);
  assert.match(controller, /if \(refreshInFlight\.current === version\) return/);
  assert.match(
    controller,
    /const response = await listManagedDevices\(baseUrl\);\s*if \(version === generation\.current\) applyResponse\(response\)/,
  );
  assert.match(controller, /if \(refreshInFlight\.current === version\) refreshInFlight\.current = null/);
  assert.match(controller, /return \(\) => \{\s*generation\.current \+= 1;\s*window\.clearInterval\(timer\)/);
  assert.match(
    controller,
    /response = await approveManagedDevice\(baseUrl, deviceId\);\s*if \(version !== generation\.current\) return/,
  );
  assert.equal(controller.match(/if \(version === generation\.current\) setBusyId\(null\)/g)?.length, 3);
  assert.match(controller, /if \(!accepted \|\| version !== generation\.current\) return;\s*setBusyId\(device\.id\)/);
  assert.match(
    controller,
    /setApprovalDialogOpen\(false\);\s*setEditingDevice\(null\);\s*setSelectedPendingIds\(\[\]\)/,
  );
});

test("workbench locks hover, focus and active geometry to prevent layout reflow on pointer interaction", () => {
  const vsCss = readFileSync(new URL("../styles/virtual-screens.css", import.meta.url), "utf8");
  const foundationCss = readFileSync(new URL("../styles/foundation.css", import.meta.url), "utf8");
  const projectionSettings = source("devices/ProjectionSettingsPanel.tsx");
  const projectionSettingsCss = source("devices/ProjectionSettingsPanel.css");
  const groupTreeCss = source("devices/DeviceGroupTree.css");
  const projectionPeers = source("devices/ProjectionPeersPanel.tsx");
  const otterConnection = source("devices/OtterConnectionSettings.tsx");
  const wallImageImport = source("devices/WallImageImport.tsx");
  assert.match(vsCss, /\.vs-screen-row\s*\{[\s\S]*?height:\s*30px/);
  assert.match(vsCss, /\.vs-screen-row__res,\s*\.vs-screen-row__actions\s*\{\s*grid-area:\s*1\s*\/\s*1/);
  assert.doesNotMatch(vsCss, /\.vs-screen-row:(?:hover|focus-within)\s+[^{]*\{\s*display:\s*none/);
  assert.match(vsCss, /\.neuro-root\s+\.vs-workbench-root\s+\.n-button\.n-compact\s*\{[\s\S]*?font-weight:\s*600/);
  assert.match(groupTreeCss, /\.vs-folder-row__count,\s*\.vs-folder-row__actions\s*\{\s*grid-area:\s*1\s*\/\s*1/);
  assert.match(foundationCss, /\.neuro-root\s+\.n-toast-stack\s*\{[\s\S]*?right:\s*16px;[\s\S]*?bottom:\s*auto;/);
  assert.match(projectionSettings, /pushAppToast\(\{\s*level:\s*"info",\s*text:\s*t\("devices\.projectionSettings\.notice\.saved"\)\s*\}\)/);
  assert.match(projectionPeers, /pushAppToast\(\{/);
  assert.match(wallImageImport, /pushAppToast\(\{/);
  for (const modal of [projectionSettings, projectionPeers, otterConnection, wallImageImport]) {
    assert.doesNotMatch(modal, /<Notice\s+tone="(?:success|danger)"/);
  }
  assert.match(projectionSettingsCss, /\.projection-rule-policy-row\s+\.n-choice-group\s*>\s*legend/);
  assert.doesNotMatch(workspace, /\bBadge\b/);
  assert.doesNotMatch(canvas, /drawerOpen/);
});
