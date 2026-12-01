import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { PLATFORM_GROUPS, PLATFORM_PRESETS } from "../components/account/platformCatalog.ts";
import { parseNAccount } from "./naccount.ts";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

test("Account rail entry and workspace isolate minimal NAccount bar + third-party hosting with zero explanatory UI", () => {
  const appTsx = read("../App.tsx");
  const railTsx = read("../components/app/AppLeftRail.tsx");
  const workspaceTsx = read("../components/account/AccountWorkspacePanel.tsx");
  const dialogTsx = read("../components/account/HostedAccountDialog.tsx");
  const zhVault = read("../locales/zh-Hans/accountVault.ts");
  const zhShell = read("../locales/zh-Hans/shell.ts");

  assert.doesNotMatch(appTsx, /AccountSubheaderTabs/);
  assert.doesNotMatch(workspaceTsx, /CloudResourcesPanel|CloudDownloadsPanel|AccountSettingsPanel/);
  assert.doesNotMatch(workspaceTsx, /revokeSession|kickDevice|sessionsMenu/);
  assert.doesNotMatch(
    workspaceTsx + dialogTsx + railTsx,
    /signedOutDesc|pendingDesc|vault\.subtitle|storageSignedOutHint|localVaultReady|cloudSyncedBadge|aiPolicyField|policyAria/,
  );
  assert.doesNotMatch(
    zhVault + zhShell,
    /\u96c6\u4e2d|\u70b9\u51fb\u53f3\u4e0a\u89d2|\u672c\u5730\u6258\u7ba1\u53ef\u7528|\u5f53\u524d\u672a\u767b\u5f55|\u4e09\u6001|\u9009\u586b/,
  );

  assert.match(railTsx, /rail-account-button/);
  assert.match(railTsx, /rail-account-avatar/);
  assert.doesNotMatch(railTsx, /rail-account-secondary/);

  assert.match(workspaceTsx, /account-identity-card/);
  assert.match(workspaceTsx, /hosted-vault-card/);
  assert.match(workspaceTsx, /vault\.syncAllLocal/);
  assert.match(workspaceTsx, /vault\.syncEntry/);
  assert.match(workspaceTsx, /showSourceTabs/);

  assert.match(dialogTsx, /hosted-vault-dialog__split/);
  assert.match(dialogTsx, /hosted-vault-dialog__sidebar/);
  assert.match(dialogTsx, /hosted-vault-dialog__detail/);
  assert.match(dialogTsx, /hosted-vault-mode-tabs/);
});

test("Platform preset catalog exposes 18+ grouped platforms and parseNAccount accepts avatar/email and /login or /oauth2/v1/authorize", () => {
  assert.equal(PLATFORM_GROUPS.length, 3);
  assert.ok(PLATFORM_PRESETS.length >= 18);
  for (const preset of PLATFORM_PRESETS) {
    assert.ok(preset.fields.length >= 1, `preset ${preset.id} must declare credential fields`);
  }

  const signedIn = parseNAccount({
    status: "signed_in",
    principal: "usr_mimi96",
    name: "Mimi96",
    email: "mimi@example.com",
    avatarUrl: "https://naccount-auth.aiaimimi.com/avatar.png",
  });
  assert.equal(signedIn.status, "signed_in");
  if (signedIn.status === "signed_in") {
    assert.equal(signedIn.principal, "usr_mimi96");
    assert.equal(signedIn.avatarUrl, "https://naccount-auth.aiaimimi.com/avatar.png");
  }

  const stateId = "A".repeat(43);
  const pending = parseNAccount({
    status: "pending",
    requestId: stateId,
    authorizationUrl: `https://naccount-auth.aiaimimi.com/login?state=${stateId}&client_id=abc`,
  });
  assert.equal(pending.status, "pending");
});
