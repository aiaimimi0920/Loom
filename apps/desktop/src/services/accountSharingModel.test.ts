import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  addFriendByHandle,
  connectTemporarySession,
  createInitialAccountSharingState,
  decideFriendRequests,
  deriveVirtualPeerId,
  endTemporarySession,
  issueTemporaryGrant,
  projectAccountSharingPeers,
  removeFriend,
  revokeTemporaryGrant,
  syncDaemonAccountView,
  toggleCloudNodePool,
  updateFriendPermission,
  virtualHubTierFromPeerId,
  type AccountSharingState,
} from "./accountSharingModel.ts";

test("deriveVirtualPeerId produces 69-char loom-<64-hex> IDs compatible with daemon projection validation", () => {
  const accountPeer = deriveVirtualPeerId("account", "cloud-home");
  const friendPeer = deriveVirtualPeerId("friend", "@partner_a");
  const tempPeer = deriveVirtualPeerId("temp", "@partner_b:X7B4-29Q0");

  for (const id of [accountPeer, friendPeer, tempPeer]) {
    assert.equal(id.length, 69);
    assert.match(id, /^loom-[0-9a-f]{64}$/);
  }
  assert.equal(virtualHubTierFromPeerId(accountPeer), "account");
  assert.equal(virtualHubTierFromPeerId(friendPeer), "friend");
  assert.equal(virtualHubTierFromPeerId(tempPeer), "temp");
  assert.equal(virtualHubTierFromPeerId("loom-" + "1".repeat(64)), null);
});

test("initial state starts completely empty with zero mock filler data and syncs daemon account view", () => {
  const initial = createInitialAccountSharingState();
  assert.equal(initial.signedIn, false);
  assert.equal(initial.handle, "");
  assert.equal(initial.cloudNodes.length, 0);
  assert.equal(initial.friends.length, 0);
  assert.equal(initial.pendingFriends.length, 0);
  assert.equal(initial.issuedGrants.length, 0);
  assert.equal(initial.tempSessions.length, 0);
  assert.equal(projectAccountSharingPeers(initial).choices.length, 0);

  const signedIn = syncDaemonAccountView(initial, {
    status: "signed_in",
    origin: "https://cloud.example.com",
    session: {
      accountId: "acc-1",
      deviceId: "00000000-0000-0000-0000-000000000001",
      username: "studio_user",
      deviceName: "Main Workstation",
      expiresAtMs: 1_900_000_000_000,
    },
  });
  assert.equal(signedIn.signedIn, true);
  assert.equal(signedIn.handle, "@studio_user");

  const withCloudNode: AccountSharingState = {
    ...signedIn,
    cloudNodes: [
      {
        nodeId: "node-1",
        peerId: deriveVirtualPeerId("account", "node-1"),
        name: "Remote Hub",
        online: true,
        poolEnabled: true,
        devices: [{ deviceId: "acct-dev-1", name: "Remote Mac", online: true }],
      },
    ],
  };
  assert.equal(projectAccountSharingPeers(withCloudNode).choices.length, 1);
  const disabledPool = toggleCloudNodePool(withCloudNode, "node-1", false);
  assert.equal(projectAccountSharingPeers(disabledPool).choices.length, 0);
});

test("friend requests, granular device exposure, and removal update state predictably", () => {
  const initial: AccountSharingState = {
    ...createInitialAccountSharingState(),
    pendingFriends: [{ requestId: "req-1", handle: "@collab_user", displayName: "Collab" }],
  };

  const approved = decideFriendRequests(initial, ["req-1"], []);
  assert.equal(approved.pendingFriends.length, 0);
  assert.ok(approved.friends.some((f) => f.handle === "@collab_user"));

  const duplicate = addFriendByHandle(approved, "collab_user");
  assert.equal(duplicate.status, "exists");

  const friend = approved.friends[0];
  const updated = updateFriendPermission(approved, friend.friendId, {
    allowPush: false,
    exposedDeviceIds: ["dev-local-1", "dev-local-2"],
  });
  const updatedFriend = updated.friends.find((f) => f.friendId === friend.friendId)!;
  assert.equal(updatedFriend.allowPush, false);
  assert.deepEqual(updatedFriend.exposedDeviceIds, ["dev-local-1", "dev-local-2"]);

  const removed = removeFriend(updated, friend.friendId);
  assert.equal(removed.friends.length, 0);
});

test("temporary auth grants and outbound account+code sessions enforce format and TTL expiration", () => {
  const now = 1_700_000_000_000;
  const initial = createInitialAccountSharingState();

  const issued = issueTemporaryGrant(initial, ["dev-local-1"], 30, now);
  assert.match(issued.grant.code, /^[A-Z0-9]{4}-[A-Z0-9]{4}$/);
  assert.equal(issued.grant.expiresAtMs, now + 30 * 60_000);

  const revoked = revokeTemporaryGrant(issued.state, issued.grant.grantId);
  assert.ok(!revoked.issuedGrants.some((g) => g.grantId === issued.grant.grantId));

  const connected = connectTemporarySession(revoked, "partner_studio", "m8q2-19z4", 120, now);
  assert.ok(connected.session);
  assert.equal(connected.session.handle, "@partner_studio");
  assert.equal(connected.session.code, "M8Q2-19Z4");

  const expiredCheck = projectAccountSharingPeers(connected.state, now + 121 * 60_000);
  assert.ok(!expiredCheck.peers.some((p) => p.peerId === connected.session!.peerId));

  const ended = endTemporarySession(connected.state, connected.session!.sessionId);
  assert.ok(!ended.tempSessions.some((s) => s.sessionId === connected.session!.sessionId));
});

test("cloud access modal and sidebar enforce single trigger button and bridged-peers-above-cloud ordering", () => {
  const readComp = (name: string) => readFileSync(new URL(`../components/devices/${name}`, import.meta.url), "utf8");
  const dialog = readComp("AccountSharingDialog.tsx");
  const externalNodes = readComp("SidebarExternalNodes.tsx");
  const tabsBar = readComp("VirtualScreenTabsBar.tsx");
  const workspace = readComp("DeviceManagementPanel.tsx");

  for (const src of [dialog, externalNodes, tabsBar]) {
    assert.match(src, /from "@neuro\/ui"/);
    assert.doesNotMatch(src, /<(?:button|input|select|textarea|details|table|h2)\b/);
    assert.doesNotMatch(src, /<Notice\s+tone="(?:success|danger)"/);
    assert.doesNotMatch(src, /[\u4e00-\u9fff]/);
  }

  assert.match(workspace, /t\("devices\.accountSharing\.buttonLabel"\)/);
  assert.match(workspace, /<AccountSharingDialog/);
  assert.doesNotMatch(externalNodes, /onOpenAccountDialog|tempConnectAction/);

  const bridgedIndex = externalNodes.indexOf("devices.projectionPeers.sidebarCount");
  const cloudIndex = externalNodes.indexOf("devices.accountSharing.sidebar.sameAccountCount");
  const friendsIndex = externalNodes.indexOf("devices.accountSharing.sidebar.friendsAndTempCount");
  assert.ok(bridgedIndex >= 0 && cloudIndex > bridgedIndex && friendsIndex > cloudIndex);
});
