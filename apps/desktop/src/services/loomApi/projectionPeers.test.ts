import assert from "node:assert/strict";
import test from "node:test";
import {
  connectProjectionPeer,
  decidePendingProjectionPeers,
  encodePeerInviteCode,
  listProjectionPeers,
  loadProjectionPeerBridge,
  parseProjectionPeerState,
  probeProjectionPeer,
  removeProjectionPeer,
  saveProjectionPeer,
  shortPeerSafetyCode,
} from "./projectionPeers.ts";
import { deleteJson } from "./transport.ts";

const peer = { peerId: "loom-" + "a".repeat(64), publicKey: "a".repeat(43) + "=", name: "PC3", origin: "https://pc3.example.test", enabled: true };
const state = { revision: 4, identity: { peerId: "loom-" + "b".repeat(64), publicKey: peer.publicKey }, peers: [peer], localConnection: null };

test("peer mutations preserve revision and identity; delete transmits JSON body", async (context) => {
  const requests: { path: string; method: string; body: unknown }[] = [];
  context.mock.method(globalThis, "fetch", async (url: string, options: RequestInit = {}) => {
    requests.push({ path: new URL(url).pathname, method: options.method ?? "GET", body: options.body ? JSON.parse(String(options.body)) : null });
    return Response.json(state);
  });
  assert.deepEqual(await listProjectionPeers("http://localhost:8765"), state);
  await saveProjectionPeer("http://localhost:8765", 4, peer);
  await removeProjectionPeer("http://localhost:8765", 4, peer.peerId);
  await deleteJson("http://localhost:8765", "/v1/old-delete");
  assert.deepEqual(requests, [
    { path: "/v1/projection-peers", method: "GET", body: null },
    { path: "/v1/projection-peers", method: "PUT", body: { expectedRevision: 4, peer } },
    { path: "/v1/projection-peers", method: "DELETE", body: { expectedRevision: 4, peerId: peer.peerId } },
    { path: "/v1/old-delete", method: "DELETE", body: null },
  ]);
});

test("a stale or different probe cannot be presented as verified", async (context) => {
  let response = { verified: true, peerId: peer.peerId, revision: 4 };
  context.mock.method(globalThis, "fetch", async () => Response.json(response));
  await probeProjectionPeer("http://localhost:8765", 4, peer.peerId);
  response = { ...response, revision: 5 };
  await assert.rejects(probeProjectionPeer("http://localhost:8765", 4, peer.peerId));
  response = { ...response, revision: 4, peerId: "other" };
  await assert.rejects(probeProjectionPeer("http://localhost:8765", 4, peer.peerId));
  response = { verified: false, peerId: peer.peerId, revision: 4 };
  await assert.rejects(probeProjectionPeer("http://localhost:8765", 4, peer.peerId));
});

test("malformed, oversized and duplicate peer settings fail closed", () => {
  const peers = Array.from({ length: 17 }, (_, index) => ({
    ...peer,
    peerId: "loom-" + index.toString(16).padStart(64, "0"),
  }));
  const atLimit = { ...state, peers: peers.slice(0, 16) };
  assert.deepEqual(parseProjectionPeerState(atLimit), atLimit);
  for (const input of [null, { ...state, revision: -1 }, { ...state, peers },
    { ...state, peers: [peer, peer] }, { ...state, peers: [{ ...peer, enabled: "yes" }] },
    { ...state, peers: [{ ...peer, name: "\u6d4b".repeat(43) }] }]) {
    assert.throws(() => parseProjectionPeerState(input), /Invalid Loom peer connection response/);
  }
});

test("revision conflicts propagate without automatic retry", async (context) => {
  let calls = 0;
  context.mock.method(globalThis, "fetch", async () => {
    calls++;
    return Response.json({ error: { message: "peer_revision_conflict" } }, { status: 409 });
  });
  await assert.rejects(saveProjectionPeer("http://localhost:8765", 4, peer), /peer_revision_conflict/);
  assert.equal(calls, 1);
});

test("public TLS export and peer certificate survive roundtrip without unbounded fields", () => {
  const certificate = "Y2VydA==";
  const input = { ...state, localConnection: { origin: peer.origin, certificate }, peers: [{ ...peer, certificate }] };
  assert.deepEqual(parseProjectionPeerState(input), input);
  for (const bad of [null, "", "x".repeat(8193)]) {
    assert.throws(() => parseProjectionPeerState({ ...input, peers: [{ ...peer, certificate: bad }] }));
  }
  assert.throws(() => parseProjectionPeerState({ ...input, localConnection: {} }));
});

test("peer safety and invite codes preserve the local public connection identity", () => {
  assert.equal(shortPeerSafetyCode("loom-9f3a7c12" + "0".repeat(56)), "9f3a-7c12");
  assert.equal(encodePeerInviteCode(state, "Studio A"), null);
  const withLan = {
    ...state,
    localConnection: { origin: "https://100.64.0.10:8766", certificate: "Y2VydA==" },
  };
  const code = encodePeerInviteCode(withLan, "  Studio Étage  ");
  assert.ok(code);
  assert.match(code, /^loom-peer:\/\/v1\.[A-Za-z0-9_-]+$/);
  const payload = Buffer.from(code.slice("loom-peer://v1.".length), "base64url").toString("utf8");
  assert.deepEqual(JSON.parse(payload), { ...state.identity, ...withLan.localConnection, name: "Studio Étage" });
});

test("peer bridge reads the directory and sends explicit connect and approval decisions", async (context) => {
  const withLan = { ...state, localConnection: { origin: "https://100.64.0.10:8766", certificate: "Y2VydA==" } };
  const bridgePayload = {
    state: withLan,
    localName: "Studio A",
    pending: [
      {
        peerId: peer.peerId,
        publicKey: peer.publicKey,
        name: "Studio B",
        origin: "https://100.64.0.20:8766",
        certificate: "Y2VydA==",
        requestedAtMs: 1000,
      },
    ],
    livePeers: [{ peerId: peer.peerId, online: true, devices: [{ deviceId: "dev-1", name: "Mac", policy: "auto" }] }],
  };
  const requests: { path: string; method: string; body: unknown }[] = [];
  context.mock.method(globalThis, "fetch", async (url: string, options: RequestInit = {}) => {
    requests.push({ path: new URL(url).pathname, method: options.method ?? "GET", body: options.body ? JSON.parse(String(options.body)) : null });
    return Response.json(bridgePayload);
  });
  const base = "http://localhost:8765";
  const rejectPeerId = "loom-" + "c".repeat(64);
  assert.deepEqual(await loadProjectionPeerBridge(base), bridgePayload);
  assert.deepEqual(await connectProjectionPeer(base, " 100.64.0.20:8766 "), bridgePayload);
  assert.deepEqual(await decidePendingProjectionPeers(base, [peer.peerId], [rejectPeerId]), bridgePayload);
  assert.deepEqual(requests, [
    { path: "/v1/projection-peers/bridge", method: "GET", body: null },
    { path: "/v1/projection-peers/connect", method: "POST", body: { target: "100.64.0.20:8766" } },
    { path: "/v1/projection-peers/decisions", method: "POST", body: { approvePeerIds: [peer.peerId], rejectPeerIds: [rejectPeerId] } },
  ]);
});
