import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const source = (name: string) => readFileSync(new URL(`../components/devices/${name}`, import.meta.url), "utf8");
const lan = source("LoomLanSettings.tsx");
const connection = source("OtterConnectionSettings.tsx");
const peers = source("ProjectionPeersPanel.tsx");
const settings = source("ProjectionSettingsPanel.tsx");
const groups = source("DeviceGroupDialog.tsx");
const groupController = source("useDeviceGroupsController.ts");
const groupMembership = readFileSync(new URL("./deviceGroupMembership.ts", import.meta.url), "utf8");
const rules = source("ProjectionRulesEditor.tsx");
const checklist = source("ProjectionDeviceChecklist.tsx");
const management = source("DeviceManagementPanel.tsx");

test("connection and projection controls use the standard package without parallel native control skins", () => {
  for (const text of [lan, connection, peers, settings, groups, rules, checklist]) {
    assert.match(text, /from "@neuro\/ui"/);
    assert.doesNotMatch(text, /<(?:button|input|select|textarea|details)\b|studio-input|ghost-button|signal-button/);
  }
  assert.doesNotMatch(management, /DeviceImageTransferPanel/);
});

test("connection code and LAN inputs collapse when disabled without participating in validation", () => {
  assert.match(connection, /<Dialog[\s\S]*?className="loom-device-dialog otter-connection-dialog"/);
  assert.match(connection, /if \(!open\) return null/);
  assert.match(
    connection,
    /<div className="otter-connection-secret" hidden=\{!passwordEnabled\} inert=\{!passwordEnabled\}>/,
  );
  assert.match(connection, /disabled=\{!passwordEnabled\}/);
  assert.match(connection, /required=\{passwordEnabled && !view\?\.loom\.passwordRequired\}/);
  assert.match(lan, /<div className="loom-lan-fields" hidden=\{!draft\.enabled\} inert=\{!draft\.enabled\}>/);
  assert.match(lan, /className="loom-lan-endpoint"/);
  assert.match(lan, /className="loom-lan-endpoint__colon"/);
  assert.doesNotMatch(lan, /statusListening|Badge/);
  assert.match(lan, /disabled=\{disabled \|\| !draft\.enabled\}/);
  assert.match(lan, /required=\{draft\.enabled\}/);
  assert.match(
    source("OtterConnectionSettings.css"),
    /width: min\(368px, calc\(100vw - 32px\)\)/,
  );
  assert.match(
    source("OtterConnectionSettings.css"),
    /\.otter-connection-dialog \.otter-connection-secret\[hidden\],\s*\.otter-connection-dialog \.loom-lan-fields\[hidden\] \{\s*display: none !important;/,
  );
  assert.match(connection, /!passwordEnabled \? \{ password: "" \} : password \? \{ password \} : \{\}/);
  assert.match(connection, /setPassword\(""\)/);
  assert.match(connection, /pushAppToast\(\{ level: "info", text: t\("devices\.otterConnection\.savedNotice"\) \}\)/);
  assert.doesNotMatch(management, /<OtterConnectionSettings\b/);
});

test("long approval labels use a select while short receive policies use a uniquely named radio group", () => {
  assert.match(connection, /<Field label=\{t\("devices\.otterConnection\.approvalLabel"\)\}>\s*<Select/);
  for (const value of ["manual", "lan", "authenticated"]) assert.ok(connection.includes(`value="${value}"`));
  assert.doesNotMatch(connection, /value="password"/);
  assert.match(rules, /useId\(\)/);
  assert.match(rules, /<SegmentedControl</);
  for (const value of ["auto", "confirm", "reject"]) assert.ok(rules.includes(`value: "${value}"`));
  assert.doesNotMatch(rules, /CheckboxGroup|configureDeviceAction|projection-rule-chips/);
  assert.match(rules, /values=\{rule\.whitelist\.groups\}/);
  assert.match(rules, /values=\{rule\.blacklistGroups\}/);
  assert.match(rules, /key=\{rule\.deviceId \+ ":whitelist"\}\s+dropdown/);
  assert.match(rules, /key=\{rule\.deviceId \+ ":blacklist"\}\s+dropdown/);
  assert.match(settings, /<ShellIcon kind="refresh" \/>/);
});

test("device choices retain exact identity, order and absent candidates during local edits", () => {
  assert.match(checklist, /choices\.length > 6 \? \(\s*<MultiSelect/);
  assert.match(checklist, /orientation="vertical"/);
  assert.match(checklist, /new Map\(props\.devices\.map\(\(device\) => \[projectionDeviceKey\(device\), device\]\)\)/);
  assert.match(checklist, /for \(const device of \[\.\.\.props\.value, \.\.\.dismissed\]\)/);
  assert.match(checklist, /const retained = props\.value\.filter/);
  assert.match(checklist, /props\.onChange\(\[\.\.\.retained, \.\.\.added\]\)/);
  assert.match(checklist, /!checked\.has\(key\) && \(!available\.has\(key\) \|\| props\.value\.length >= 64\)/);
  assert.match(checklist, /title=\{device\.peerId \?/);
  assert.match(checklist, /searchText:/);
  assert.doesNotMatch(checklist, /JSON\.parse|key\.split/);
});

test("projection settings preserve validation, CAS failure drafts and explicit refresh confirmation", () => {
  assert.doesNotMatch(settings, /ProjectionGroupsEditor|PolicyTab/);
  assert.match(settings, /view\.settings\.groups\.some\(\(group\) => !!projectionGroupNameError\(group\.name\)\)/);
  assert.match(settings, /await requestAppConfirmation\(\{\s*title: t\("devices\.projectionSettings\.confirmRefresh\.title"\)/);
  assert.match(settings, /saveProjectionSettings\(baseUrl, view\.settings\)/);
  assert.match(groupMembership, /groups: rule\.whitelist\.groups\.filter/);
  assert.match(groupController, /removeProjectionGroupAndCleanRules/);
  assert.match(settings, /tf\("devices\.projectionSettings\.error\.unconfirmedDraftKept"/);
  assert.match(groups, /new TextEncoder|projectionGroupNameError\(group\.name\)/);
  assert.match(groups, /key=\{group\.groupId\}/);
  assert.match(peers, /message: trustWarning/);
  assert.doesNotMatch(peers, /peerPublicKeyLabel|peerCertLabel/);
});

test("peer certificates are encoded only on copy, not on each connection form render", () => {
  assert.equal(peers.match(/encodePeerInviteCode\(/g)?.length, 1);
  assert.match(peers, /const copyInviteCode = async \(\) => \{[^}]*try \{[^}]*encodePeerInviteCode\(bridge\.state, bridge\.localName\)[^}]*navigator\.clipboard\.writeText\(inviteCode\)/);
  assert.match(peers, /localOrigin \? \([\s\S]*?onClick=\{\(\) => void copyInviteCode\(\)\}/);
});

test("loading labels remain fixed and the connection dialog ignores obsolete responses", () => {
  assert.match(
    connection,
    /loading=\{busy\} disabled=\{!online \|\| busy \|\| !ready \|\| !dirty\}>\s*\{t\("devices\.common\.save"\)\}/,
  );
  assert.match(settings, /loading=\{operation === "save"\}/);
  assert.match(
    connection,
    /Promise\.all\(\[loadOtterConnections\(baseUrl\), loadLoomLanSettings\(baseUrl\)\]\)\s*\.then\(\(\[nextPolicy, nextLan\]\) => \{\s*if \(current !== epoch\.current\) return;\s*setView\(nextPolicy\)/,
  );
  assert.match(connection, /return \(\) => \{\s*epoch\.current \+= 1;\s*\};\s*\}, \[open, baseUrl, online\]\)/);
});

test("long identities remain contextual accessible names rather than expanding action labels", () => {
  assert.match(peers, /aria-label=\{tf\("devices\.projectionPeers\.removePeerAriaLabel", \{ name: peer\.name \}\)\}/);
  assert.match(groups, /aria-label=\{tf\("devices\.projectionGroups\.removeAriaLabel", \{ name: group\.name \}\)\}/);
  assert.doesNotMatch(peers, /\{peer\.name\}\s*<\/Button>/);
  assert.doesNotMatch(groups, /\{group\.name\}\s*<\/Button>/);
  assert.match(source("DeviceGroupTree.css"), /\.vs-folder-group\s*\{[\s\S]*?min-width: 0/);
});
