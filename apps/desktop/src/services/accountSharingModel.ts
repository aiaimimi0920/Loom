// Cloud Access UI state model: same-account cloud hubs, friend permissions, and temporary auth grants.
import { uiFormat, uiText } from "../i18n/index.ts";
import type { AccountView } from "./accountLogin.ts";
import type { LiveProjectionPeer, ProjectionPeer } from "./loomApi/projectionPeers.ts";
import type { ProjectionDeviceChoice } from "./loomApi/projectionSettings.ts";
import { randomId } from "./randomId.ts";

export type AccountSharingTab = "account" | "friends" | "temp";
export type VirtualHubTier = "account" | "friend" | "temp";

export interface SharedRemoteDevice {
  deviceId: string;
  name: string;
  online: boolean;
}

export interface SameAccountCloudNode {
  nodeId: string;
  peerId: string;
  name: string;
  online: boolean;
  poolEnabled: boolean;
  devices: SharedRemoteDevice[];
}

export interface AccountFriend {
  friendId: string;
  peerId: string;
  handle: string;
  displayName: string;
  shortName: string;
  online: boolean;
  allowPush: boolean;
  exposedDeviceIds: string[];
  sharedDevices: SharedRemoteDevice[];
}

export interface PendingFriendRequest {
  requestId: string;
  handle: string;
  displayName: string;
}

export interface TemporaryAuthGrant {
  grantId: string;
  code: string;
  exposedDeviceIds: string[];
  expiresAtMs: number;
}

export interface OutboundTemporarySession {
  sessionId: string;
  peerId: string;
  handle: string;
  code: string;
  expiresAtMs: number;
  devices: SharedRemoteDevice[];
}

export interface AccountSharingState {
  signedIn: boolean;
  handle: string;
  cloudNodes: SameAccountCloudNode[];
  friends: AccountFriend[];
  pendingFriends: PendingFriendRequest[];
  issuedGrants: TemporaryAuthGrant[];
  tempSessions: OutboundTemporarySession[];
}

export interface VirtualPeerProjection {
  peers: ProjectionPeer[];
  livePeers: LiveProjectionPeer[];
  choices: ProjectionDeviceChoice[];
  originTagByPeerId: Map<string, { tag: string; tier: VirtualHubTier }>;
}

const LEGACY_PREVIEW_STORAGE_KEY = "loom.accountSharing.uiPreview.v1";
const STORAGE_KEY = "loom.accountSharing.state.v1";
const TIER_HEX_PREFIX: Record<VirtualHubTier, string> = {
  account: "aa01",
  friend: "bb02",
  temp: "cc03",
};

function fnvHex32(input: string, seed: number): string {
  let hash = seed >>> 0;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, "0");
}

// Produces a deterministic 69-char "loom-" + 64-lowercase-hex peerId compatible with /v1/projection-settings.
export function deriveVirtualPeerId(tier: VirtualHubTier, key: string): string {
  const lanes = [
    0x811c9dc5, 0x9e3779b9, 0x85ebca6b, 0xc2b2ae35,
    0x27d4eb2f, 0x165667b1, 0xd3a2646c, 0xfd7046c5,
  ]
    .map((seed, index) => fnvHex32(`${tier}:${index}:${key}`, seed))
    .join("");
  return `loom-${TIER_HEX_PREFIX[tier]}${lanes.slice(4, 64)}`;
}

export function virtualHubTierFromPeerId(peerId: string | undefined): VirtualHubTier | null {
  if (!peerId || !peerId.startsWith("loom-") || peerId.length !== 69) return null;
  const prefix = peerId.slice(5, 9);
  if (prefix === TIER_HEX_PREFIX.account) return "account";
  if (prefix === TIER_HEX_PREFIX.friend) return "friend";
  if (prefix === TIER_HEX_PREFIX.temp) return "temp";
  return null;
}

export function normalizeAccountHandle(raw: string): string {
  const cleaned = raw.trim().replace(/^@+/, "").replace(/\s+/g, "_").slice(0, 48);
  return cleaned ? `@${cleaned}` : "";
}

export function normalizeTempAuthCode(raw: string): string {
  return raw.trim().toUpperCase().replace(/[^A-Z0-9-]/g, "").slice(0, 19);
}

export function generateTempAuthCode(): string {
  const alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
  const raw = randomId().replace(/[^a-zA-Z0-9]/g, "").toUpperCase();
  const pick = (idx: number) => alphabet[(raw.charCodeAt(idx % raw.length) + idx * 7) % alphabet.length];
  return `${pick(0)}${pick(1)}${pick(2)}${pick(3)}-${pick(4)}${pick(5)}${pick(6)}${pick(7)}`;
}

export function formatRemainingDuration(expiresAtMs: number, nowMs = Date.now()): string {
  const remainingMinutes = Math.max(1, Math.ceil((expiresAtMs - nowMs) / 60_000));
  if (remainingMinutes >= 90) {
    return uiFormat("devices.accountSharing.temp.remainingHours", {
      hours: Math.round(remainingMinutes / 60),
    });
  }
  return uiFormat("devices.accountSharing.temp.remainingMinutes", { minutes: remainingMinutes });
}

export function createInitialAccountSharingState(): AccountSharingState {
  return {
    signedIn: false,
    handle: "",
    cloudNodes: [],
    friends: [],
    pendingFriends: [],
    issuedGrants: [],
    tempSessions: [],
  };
}

export function pruneExpiredTemporaryItems(state: AccountSharingState, nowMs = Date.now()): AccountSharingState {
  const issuedGrants = state.issuedGrants.filter((item) => item.expiresAtMs > nowMs);
  const tempSessions = state.tempSessions.filter((item) => item.expiresAtMs > nowMs);
  if (issuedGrants.length === state.issuedGrants.length && tempSessions.length === state.tempSessions.length) {
    return state;
  }
  return { ...state, issuedGrants, tempSessions };
}

export function syncDaemonAccountView(state: AccountSharingState, view: AccountView): AccountSharingState {
  if (view.status === "signed_in") {
    const handle = normalizeAccountHandle(view.session.username || view.session.accountId);
    return { ...state, signedIn: true, handle };
  }
  return { ...state, signedIn: false, handle: "" };
}

export function toggleCloudNodePool(state: AccountSharingState, nodeId: string, poolEnabled: boolean): AccountSharingState {
  return {
    ...state,
    cloudNodes: state.cloudNodes.map((node) => (node.nodeId === nodeId ? { ...node, poolEnabled } : node)),
  };
}

export function addFriendByHandle(
  state: AccountSharingState,
  rawHandle: string,
  defaultExposedIds: readonly string[] = [],
  sharedDevices: readonly SharedRemoteDevice[] = [],
): { state: AccountSharingState; status: "added" | "exists" | "invalid"; handle: string } {
  const handle = normalizeAccountHandle(rawHandle);
  if (!handle || handle.length < 3) return { state, status: "invalid", handle: "" };
  if (state.friends.some((item) => item.handle.toLowerCase() === handle.toLowerCase())) {
    return { state, status: "exists", handle };
  }
  const matchingPending = state.pendingFriends.find((req) => req.handle.toLowerCase() === handle.toLowerCase());
  const bare = handle.slice(1);
  const displayName = matchingPending?.displayName ?? bare;
  const nextFriend: AccountFriend = {
    friendId: `friend-${randomId()}`,
    peerId: deriveVirtualPeerId("friend", handle.toLowerCase()),
    handle,
    displayName,
    shortName: displayName.slice(0, 8),
    online: false,
    allowPush: true,
    exposedDeviceIds: [...defaultExposedIds].slice(0, 64),
    sharedDevices: [...sharedDevices].slice(0, 64),
  };
  return {
    status: "added",
    handle,
    state: {
      ...state,
      friends: [...state.friends, nextFriend].slice(0, 64),
      pendingFriends: matchingPending
        ? state.pendingFriends.filter((req) => req.requestId !== matchingPending.requestId)
        : state.pendingFriends,
    },
  };
}

export function decideFriendRequests(
  state: AccountSharingState,
  approveIds: readonly string[],
  rejectIds: readonly string[],
): AccountSharingState {
  const approveSet = new Set(approveIds);
  const rejectSet = new Set(rejectIds);
  let next = state;
  for (const req of state.pendingFriends) {
    if (approveSet.has(req.requestId)) {
      next = addFriendByHandle(next, req.handle).state;
    }
  }
  return {
    ...next,
    pendingFriends: next.pendingFriends.filter(
      (req) => !approveSet.has(req.requestId) && !rejectSet.has(req.requestId),
    ),
  };
}

export function updateFriendPermission(
  state: AccountSharingState,
  friendId: string,
  patch: { allowPush?: boolean; exposedDeviceIds?: string[] },
): AccountSharingState {
  return {
    ...state,
    friends: state.friends.map((friend) =>
      friend.friendId === friendId
        ? {
            ...friend,
            ...(patch.allowPush === undefined ? {} : { allowPush: patch.allowPush }),
            ...(patch.exposedDeviceIds === undefined
              ? {}
              : { exposedDeviceIds: patch.exposedDeviceIds.slice(0, 64) }),
          }
        : friend,
    ),
  };
}

export function removeFriend(state: AccountSharingState, friendId: string): AccountSharingState {
  return { ...state, friends: state.friends.filter((item) => item.friendId !== friendId) };
}

export function issueTemporaryGrant(
  state: AccountSharingState,
  exposedDeviceIds: readonly string[],
  ttlMinutes: number,
  nowMs = Date.now(),
): { state: AccountSharingState; grant: TemporaryAuthGrant } {
  const grant: TemporaryAuthGrant = {
    grantId: `grant-${randomId()}`,
    code: generateTempAuthCode(),
    exposedDeviceIds: [...exposedDeviceIds].slice(0, 64),
    expiresAtMs: nowMs + Math.max(5, ttlMinutes) * 60_000,
  };
  return {
    grant,
    state: {
      ...pruneExpiredTemporaryItems(state, nowMs),
      issuedGrants: [grant, ...state.issuedGrants].slice(0, 16),
    },
  };
}

export function revokeTemporaryGrant(state: AccountSharingState, grantId: string): AccountSharingState {
  return { ...state, issuedGrants: state.issuedGrants.filter((item) => item.grantId !== grantId) };
}

export function connectTemporarySession(
  state: AccountSharingState,
  rawHandle: string,
  rawCode: string,
  ttlMinutes = 30,
  nowMs = Date.now(),
): { state: AccountSharingState; session: OutboundTemporarySession | null } {
  const handle = normalizeAccountHandle(rawHandle);
  const code = normalizeTempAuthCode(rawCode);
  if (!handle || code.length < 4) return { state, session: null };
  const slug = handle.slice(1).replace(/[^a-zA-Z0-9_-]/g, "-") || "guest";
  const peerId = deriveVirtualPeerId("temp", `${handle.toLowerCase()}:${code}`);
  const session: OutboundTemporarySession = {
    sessionId: `tsess-${randomId()}`,
    peerId,
    handle,
    code,
    expiresAtMs: nowMs + Math.max(5, ttlMinutes) * 60_000,
    devices: [
      {
        deviceId: `temp-${slug}-screen`,
        name: uiFormat("devices.accountSharing.temp.remoteScreenName", { handle }),
        online: true,
      },
    ],
  };
  const filtered = pruneExpiredTemporaryItems(state, nowMs).tempSessions.filter((item) => item.peerId !== peerId);
  return {
    session,
    state: { ...state, tempSessions: [session, ...filtered].slice(0, 16) },
  };
}

export function endTemporarySession(state: AccountSharingState, sessionId: string): AccountSharingState {
  return { ...state, tempSessions: state.tempSessions.filter((item) => item.sessionId !== sessionId) };
}

const SYNTHETIC_PUBKEY = "0".repeat(64);

function makeVirtualPeer(peerId: string, name: string): ProjectionPeer {
  return {
    peerId,
    name,
    origin: "https://127.0.0.1:41820",
    publicKey: SYNTHETIC_PUBKEY,
    enabled: true,
  };
}

export function projectAccountSharingPeers(
  rawState: AccountSharingState,
  nowMs = Date.now(),
): VirtualPeerProjection {
  const state = pruneExpiredTemporaryItems(rawState, nowMs);
  const peers: ProjectionPeer[] = [];
  const livePeers: LiveProjectionPeer[] = [];
  const choices: ProjectionDeviceChoice[] = [];
  const originTagByPeerId = new Map<string, { tag: string; tier: VirtualHubTier }>();

  for (const node of state.cloudNodes) {
    if (!node.poolEnabled) continue;
    peers.push(makeVirtualPeer(node.peerId, node.name));
    livePeers.push({
      peerId: node.peerId,
      online: node.online,
      devices: node.devices.map((d) => ({ deviceId: d.deviceId, name: d.name, policy: "confirm" })),
    });
    originTagByPeerId.set(node.peerId, {
      tag: uiText("devices.accountSharing.sidebar.originSameAccount"),
      tier: "account",
    });
    for (const dev of node.devices) {
      choices.push({ peerId: node.peerId, deviceId: dev.deviceId, name: `${node.name} / ${dev.name}` });
    }
  }

  for (const friend of state.friends) {
    if (friend.sharedDevices.length === 0) continue;
    peers.push(makeVirtualPeer(friend.peerId, friend.displayName));
    livePeers.push({
      peerId: friend.peerId,
      online: friend.online,
      devices: friend.sharedDevices.map((d) => ({ deviceId: d.deviceId, name: d.name, policy: "confirm" })),
    });
    originTagByPeerId.set(friend.peerId, {
      tag: uiFormat("devices.accountSharing.sidebar.originFriend", { name: friend.shortName }),
      tier: "friend",
    });
    for (const dev of friend.sharedDevices) {
      choices.push({ peerId: friend.peerId, deviceId: dev.deviceId, name: `${friend.displayName} / ${dev.name}` });
    }
  }

  for (const session of state.tempSessions) {
    peers.push(makeVirtualPeer(session.peerId, session.handle));
    livePeers.push({
      peerId: session.peerId,
      online: true,
      devices: session.devices.map((d) => ({ deviceId: d.deviceId, name: d.name, policy: "confirm" })),
    });
    originTagByPeerId.set(session.peerId, {
      tag: uiText("devices.accountSharing.sidebar.originTempShort"),
      tier: "temp",
    });
    for (const dev of session.devices) {
      choices.push({ peerId: session.peerId, deviceId: dev.deviceId, name: `${session.handle} / ${dev.name}` });
    }
  }

  return { peers, livePeers, choices, originTagByPeerId };
}

export function loadAccountSharingState(nowMs = Date.now()): AccountSharingState {
  if (typeof localStorage === "undefined") return createInitialAccountSharingState();
  try {
    localStorage.removeItem(LEGACY_PREVIEW_STORAGE_KEY);
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return createInitialAccountSharingState();
    const parsed = JSON.parse(raw) as Partial<AccountSharingState>;
    if (
      typeof parsed !== "object" ||
      parsed === null ||
      typeof parsed.signedIn !== "boolean" ||
      typeof parsed.handle !== "string" ||
      !Array.isArray(parsed.cloudNodes) ||
      !Array.isArray(parsed.friends) ||
      !Array.isArray(parsed.pendingFriends) ||
      !Array.isArray(parsed.issuedGrants) ||
      !Array.isArray(parsed.tempSessions)
    ) {
      return createInitialAccountSharingState();
    }
    return pruneExpiredTemporaryItems(
      {
        signedIn: parsed.signedIn,
        handle: parsed.handle ? normalizeAccountHandle(parsed.handle) : "",
        cloudNodes: parsed.cloudNodes.slice(0, 32),
        friends: parsed.friends.slice(0, 64),
        pendingFriends: parsed.pendingFriends.slice(0, 32),
        issuedGrants: parsed.issuedGrants.slice(0, 16),
        tempSessions: parsed.tempSessions.slice(0, 16),
      },
      nowMs,
    );
  } catch {
    return createInitialAccountSharingState();
  }
}

export function saveAccountSharingState(state: AccountSharingState): void {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch {
    // Ignore storage quota errors in restricted webviews.
  }
}
