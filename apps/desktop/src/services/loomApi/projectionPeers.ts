import { uiText } from "../../i18n/index.ts";
import { deleteJson, getJson, postJson, putJson } from "./transport.ts";

export interface ProjectionPeerIdentity { peerId: string; publicKey: string }
export interface ProjectionPeer extends ProjectionPeerIdentity { name: string; origin: string; certificate?: string; enabled: boolean }
export interface ProjectionPeerState {
  revision: number; identity: ProjectionPeerIdentity; peers: ProjectionPeer[];
  localConnection: { origin: string; certificate: string } | null;
}
export interface PendingProjectionPeer extends ProjectionPeerIdentity {
  name: string;
  origin: string;
  certificate?: string;
  requestedAtMs: number;
}
export interface LivePeerCatalogDevice {
  deviceId: string;
  name: string;
  policy: string;
}
export interface LiveProjectionPeer {
  peerId: string;
  online: boolean;
  devices: LivePeerCatalogDevice[];
}
export interface ProjectionPeerBridgeView {
  state: ProjectionPeerState;
  localName: string;
  pending: PendingProjectionPeer[];
  livePeers: LiveProjectionPeer[];
}

const path = "/v1/projection-peers";
const invalid = () => new Error(uiText("devices.projectionPeers.error.invalidResponse"));

function record(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw invalid();
  return value as Record<string, unknown>;
}
function text(value: unknown, max: number): string {
  if (typeof value !== "string" || !value || new TextEncoder().encode(value).length > max) throw invalid();
  return value;
}
function identity(value: unknown): ProjectionPeerIdentity {
  const item = record(value);
  return { peerId: text(item.peerId, 69), publicKey: text(item.publicKey, 44) };
}

export function parseProjectionPeerState(value: unknown): ProjectionPeerState {
  const item = record(value);
  if (!Number.isSafeInteger(item.revision) || (item.revision as number) < 0
    || !Array.isArray(item.peers) || item.peers.length > 16) throw invalid();
  const peers = item.peers.map((value): ProjectionPeer => {
    const peer = record(value);
    if (typeof peer.enabled !== "boolean") throw invalid();
    return { ...identity(peer), name: text(peer.name, 128), origin: text(peer.origin, 256), enabled: peer.enabled,
      ...(peer.certificate === undefined ? {} : { certificate: text(peer.certificate, 8192) }) };
  });
  if (new Set(peers.map((peer) => peer.peerId)).size !== peers.length) throw invalid();
  const connection = item.localConnection === null ? null : record(item.localConnection);
  return { revision: item.revision as number, identity: identity(item.identity), peers,
    localConnection: connection && { origin: text(connection.origin, 256), certificate: text(connection.certificate, 8192) } };
}

export function parseProjectionPeerBridgeView(value: unknown): ProjectionPeerBridgeView {
  const root = record(value);
  const state = parseProjectionPeerState(root.state);
  const localName = typeof root.localName === "string" && root.localName.trim() ? text(root.localName, 256) : "Loom";
  if (!Array.isArray(root.pending) || root.pending.length > 16 || !Array.isArray(root.livePeers) || root.livePeers.length > 16) {
    throw invalid();
  }
  const pending = root.pending.map((entry): PendingProjectionPeer => {
    const item = record(entry);
    if (!Number.isSafeInteger(item.requestedAtMs) || (item.requestedAtMs as number) < 0) throw invalid();
    return {
      ...identity(item),
      name: text(item.name, 128),
      origin: text(item.origin, 256),
      requestedAtMs: item.requestedAtMs as number,
      ...(item.certificate === undefined ? {} : { certificate: text(item.certificate, 8192) }),
    };
  });
  const livePeers = root.livePeers.map((entry): LiveProjectionPeer => {
    const item = record(entry);
    if (typeof item.online !== "boolean" || !Array.isArray(item.devices) || item.devices.length > 64) throw invalid();
    return {
      peerId: text(item.peerId, 69),
      online: item.online,
      devices: item.devices.map((dev): LivePeerCatalogDevice => {
        const d = record(dev);
        return {
          deviceId: text(d.deviceId, 160),
          name: text(d.name, 1024),
          policy: text(d.policy, 32),
        };
      }),
    };
  });
  return { state, localName, pending, livePeers };
}

export function shortPeerSafetyCode(peerId: string): string {
  const clean = peerId.startsWith("loom-") ? peerId.slice(5) : peerId;
  return clean.length >= 8 ? `${clean.slice(0, 4)}-${clean.slice(4, 8)}` : clean;
}

export function encodePeerInviteCode(state: ProjectionPeerState, localName: string): string | null {
  if (!state.localConnection) return null;
  const payload = JSON.stringify({
    peerId: state.identity.peerId,
    name: localName.trim() || "Loom",
    origin: state.localConnection.origin,
    publicKey: state.identity.publicKey,
    certificate: state.localConnection.certificate,
  });
  const bytes = new TextEncoder().encode(payload);
  let binary = "";
  for (const b of bytes) binary += String.fromCharCode(b);
  const b64url = btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
  return `loom-peer://v1.${b64url}`;
}

export async function listProjectionPeers(baseUrl: string): Promise<ProjectionPeerState> {
  return parseProjectionPeerState(await getJson<unknown>(baseUrl, path));
}
export async function saveProjectionPeer(baseUrl: string, expectedRevision: number, peer: ProjectionPeer): Promise<ProjectionPeerState> {
  return parseProjectionPeerState(await putJson<unknown>(baseUrl, path, { expectedRevision, peer }));
}
export async function removeProjectionPeer(baseUrl: string, expectedRevision: number, peerId: string): Promise<ProjectionPeerState> {
  return parseProjectionPeerState(await deleteJson<unknown>(baseUrl, path, { expectedRevision, peerId }));
}
export async function probeProjectionPeer(baseUrl: string, expectedRevision: number, peerId: string): Promise<void> {
  const result = record(await postJson<unknown>(baseUrl, path + "/probe", { peerId }));
  if (result.verified !== true || result.peerId !== peerId || result.revision !== expectedRevision) throw invalid();
}
export async function loadProjectionPeerBridge(baseUrl: string): Promise<ProjectionPeerBridgeView> {
  return parseProjectionPeerBridgeView(await getJson<unknown>(baseUrl, path + "/bridge"));
}
export async function connectProjectionPeer(baseUrl: string, target: string): Promise<ProjectionPeerBridgeView> {
  return parseProjectionPeerBridgeView(await postJson<unknown>(baseUrl, path + "/connect", { target: target.trim() }));
}
export async function decidePendingProjectionPeers(
  baseUrl: string,
  approvePeerIds: readonly string[],
  rejectPeerIds: readonly string[],
): Promise<ProjectionPeerBridgeView> {
  return parseProjectionPeerBridgeView(
    await postJson<unknown>(baseUrl, path + "/decisions", { approvePeerIds, rejectPeerIds }),
  );
}
