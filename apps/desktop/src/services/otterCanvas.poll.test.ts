import assert from "node:assert/strict";
import test from "node:test";
import { createSingleFlightGate } from "./latestRequest.ts";
import {
  createOtterCanvasReader,
  DEFAULT_LIVE_CANVAS_TARGET,
  listOtterCanvasSources,
  readOtterCanvasSnapshot,
  sameOtterCanvasSources,
  updateOwnedCanvasSnapshot,
} from "./otterCanvas.ts";
import { snapshot } from "./otterCanvas.test-fixtures.ts";

const baseUrl = "http://127.0.0.1:18765";
const route = "/v1/hook-bridge/canvas";
const tokenA = "a".repeat(64);
const tokenB = "b".repeat(64);

test("discovery skips identical source lists but retains picker order, identity and status updates", () => {
  const local = { id: "device:a", deviceId: "a", name: "A", isLocal: true, online: true, nodeCount: 1 };
  const remote = { ...local, id: "device:b", deviceId: "b", name: "B", isLocal: false };
  const desktop = { id: "wall:1", kind: "wall" as const, name: "Wall" };
  const current = { devices: [local, remote], desktops: [desktop] };
  assert.ok(sameOtterCanvasSources(current, { devices: [{ ...local }, { ...remote }], desktops: [{ ...desktop }] }));
  assert.ok(!sameOtterCanvasSources(current, { ...current, devices: [remote, local] }));
  assert.ok(!sameOtterCanvasSources(current, { ...current, devices: [local] }));
  assert.ok(!sameOtterCanvasSources(current, { ...current, desktops: [] }));
  for (const change of [{ id: "device:c" }, { deviceId: "c" }, { name: "C" }, { isLocal: true },
    { online: false }, { nodeCount: 2 }]) {
    assert.ok(!sameOtterCanvasSources(current, { ...current, devices: [local, { ...remote, ...change }] }));
  }
  for (const change of [{ id: "wall:2" }, { name: "Wall 2" }, { kind: "group" as const }]) {
    assert.ok(!sameOtterCanvasSources(current, { ...current, desktops: [{ ...desktop, ...change }] }));
  }
});

test("malformed discovery is a read failure, not confirmation that the selected target disappeared", async context => {
  const original = globalThis.fetch;
  context.after(() => { globalThis.fetch = original; });
  const device = { id: "device:a", deviceId: "a", name: "A", isLocal: true, online: true, nodeCount: 1 };
  for (const reply of [null, {}, { devices: "offline" }, { devices: [null] },
    { devices: [{ ...device, nodeCount: -1 }] }, { devices: [], desktops: [{ id: "x", kind: "bad", name: "A" }] }]) {
    globalThis.fetch = async () => Response.json(reply);
    await assert.rejects(listOtterCanvasSources(baseUrl));
  }
  globalThis.fetch = async () => Response.json({ devices: [device] });
  assert.deepEqual(await listOtterCanvasSources(baseUrl), { devices: [device], desktops: [] });
});

test("browser polling reuses only accepted cursors and applies same-revision changes", async (context) => {
  const original = globalThis.fetch;
  context.after(() => { globalThis.fetch = original; });
  const calls: string[] = [];
  const replies = [
    Response.json({ snapshot, canvasToken: tokenA }),
    Response.json({ unchanged: true }),
    Response.json({ error: { message: "poll unavailable" } }, { status: 500 }),
    Response.json({ snapshot, canvasToken: "invalid&target=device:other" }),
    Response.json({ snapshot: {}, canvasToken: tokenB }),
    Response.json({ snapshot: { ...snapshot, bounds: { ...snapshot.bounds, x: 7 } }, canvasToken: tokenB }),
    Response.json({ unchanged: true }),
  ];
  globalThis.fetch = async (input, init) => {
    assert.equal(init?.credentials, "same-origin");
    calls.push(String(input));
    return replies.shift()!;
  };
  const reader = createOtterCanvasReader(baseUrl, DEFAULT_LIVE_CANVAS_TARGET);
  const first = await reader.read();
  assert.ok(first);
  const previous = updateOwnedCanvasSnapshot(null, baseUrl, first);
  assert.equal(await reader.read(), null);
  await assert.rejects(reader.read(), /poll unavailable/);
  await assert.rejects(reader.read());
  await assert.rejects(reader.read());
  const changed = await reader.read();
  assert.ok(changed);
  assert.equal(changed.revision, first.revision);
  const next = updateOwnedCanvasSnapshot(previous, baseUrl, changed);
  assert.equal(next.snapshot.bounds.x, 7);
  assert.equal(await reader.read(), null);
  assert.deepEqual(calls, ["initial", tokenA, tokenA, tokenA, tokenA, tokenA, tokenB]
    .map(token => `${baseUrl}${route}?ifCanvasToken=${token}`));
});

test("legacy snapshots and unavailable sessions preserve the original fallback behavior", async (context) => {
  const original = globalThis.fetch;
  context.after(() => { globalThis.fetch = original; });
  const calls: string[] = [];
  const replies = [
    snapshot,
    { unchanged: true },
    snapshot,
    { snapshot: { ...snapshot, available: false, nodes: [] }, canvasToken: tokenA },
    { unchanged: true },
    snapshot,
    snapshot,
  ];
  globalThis.fetch = async input => {
    calls.push(String(input));
    return Response.json(replies.shift());
  };
  assert.deepEqual(await readOtterCanvasSnapshot(baseUrl), snapshot);
  const reader = createOtterCanvasReader(baseUrl);
  await assert.rejects(reader.read());
  const first = await reader.read();
  assert.ok(first);
  const previous = updateOwnedCanvasSnapshot(null, baseUrl, first);
  const missing = await reader.read();
  assert.ok(missing);
  assert.equal(updateOwnedCanvasSnapshot(previous, baseUrl, missing), previous);
  assert.equal(await reader.read(), null);
  assert.deepEqual(await reader.read(), snapshot);
  assert.deepEqual(await reader.read(), snapshot);
  assert.deepEqual(calls, [
    baseUrl + route,
    ...["initial", "initial", "initial", tokenA, tokenA, "initial"]
      .map(token => `${baseUrl}${route}?ifCanvasToken=${token}`),
  ]);
});

test("Tauri polling confines late completions to one daemon and encoded target", async (context) => {
  const names = ["window", "isTauri", "__TAURI_INTERNALS__"];
  const original = names.map(name => Object.getOwnPropertyDescriptor(globalThis, name));
  context.after(() => names.forEach((name, index) => {
    const descriptor = original[index];
    if (descriptor) Object.defineProperty(globalThis, name, descriptor);
    else Reflect.deleteProperty(globalThis, name);
  }));
  Reflect.set(globalThis, "window", globalThis);
  Reflect.set(globalThis, "isTauri", true);
  let release!: () => void;
  const pending = new Promise<void>(resolve => { release = resolve; });
  context.after(() => release());
  const calls: string[] = [];
  Reflect.set(globalThis, "__TAURI_INTERNALS__", {
    async invoke(command: string, args: { baseUrl: string; path: string }) {
      assert.equal(command, "get_loom_daemon_json");
      calls.push(args.baseUrl + args.path);
      if (calls.length === 1) {
        await pending;
        return { snapshot, canvasToken: tokenA };
      }
      if (args.path.endsWith(tokenB)) return { unchanged: true };
      return { snapshot, canvasToken: tokenB };
    },
  });
  const otherUrl = "http://127.0.0.1:18766";
  const from = createOtterCanvasReader(baseUrl, "device:A").read();
  const target = "group:B&x";
  const reader = createOtterCanvasReader(baseUrl, target);
  const flight = createSingleFlightGate();
  const first = flight.run(reader.read);
  assert.equal(flight.run(reader.read), first);
  assert.equal((await first)?.canvasToken, tokenB);
  release();
  assert.equal((await from)?.canvasToken, tokenA);
  assert.equal(await reader.read(), null);
  assert.equal((await createOtterCanvasReader(otherUrl, target).read())?.canvasToken, tokenB);
  assert.deepEqual(calls, [
    `${baseUrl}${route}?target=device%3AA&ifCanvasToken=initial`,
    `${baseUrl}${route}?target=group%3AB%26x&ifCanvasToken=initial`,
    `${baseUrl}${route}?target=group%3AB%26x&ifCanvasToken=${tokenB}`,
    `${otherUrl}${route}?target=group%3AB%26x&ifCanvasToken=initial`,
  ]);
});
