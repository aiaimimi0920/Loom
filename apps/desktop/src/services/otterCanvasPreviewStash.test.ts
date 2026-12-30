import assert from "node:assert/strict";
import test from "node:test";
import { createPreviewStash } from "./otterCanvasPreviewStash.ts";

const path = (id: number) => `/v1/hook-bridge/canvas/nodes/pin-${id}/preview?v=0123456789abcdef`;
const raster = new Blob(["image"]);

test("only versioned daemon previews transfer once, with exact node, target and version", t => {
  const stash = createPreviewStash();
  t.after(stash.reset);
  const target = path(1).replace("?v=", "?target=wall%3Aone&v=");
  stash.acquire(target)!.release(raster);
  for (const other of [path(1), target.replace("one", "two"), target.replace("pin-1", "pin-2"), target.slice(0, -1) + "0"]) {
    assert.equal(stash.acquire(other)!.blob, undefined);
  }
  assert.equal(stash.acquire(target)!.blob, raster);
  assert.equal(stash.acquire(target)!.blob, undefined);
  for (const invalid of [path(1).split("?")[0], path(1) + "&extra=true", path(1).slice(0, -1),
    "https://example.com" + path(1), path(1).replace("pin-1", "x".repeat(2048))]) {
    assert.equal(stash.acquire(invalid), null);
  }
});

test("reset drops offscreen entries and invalidates late releases without affecting another layer", t => {
  const stash = createPreviewStash(), other = createPreviewStash();
  t.after(stash.reset);
  t.after(other.reset);
  const old = stash.acquire(path(1))!;
  stash.acquire(path(2))!.release(raster);
  assert.equal(other.acquire(path(2))!.blob, undefined);
  stash.reset();
  stash.acquire(path(1))!.release(raster);
  old.release(new Blob(["stale"]));
  assert.equal(stash.acquire(path(1))!.blob, raster);
  assert.equal(stash.acquire(path(2))!.blob, undefined);
});

test("a suspended timer and repeated handoffs cannot extend the original five-second deadline", t => {
  let time = 0;
  const stash = createPreviewStash(() => time);
  t.after(stash.reset);
  for (let i = 0; i < 3; i++) stash.acquire(path(i))!.release(raster);
  time = 4999;
  const visible = stash.acquire(path(0))!;
  assert.equal(visible.blob, raster);
  visible.release(raster);
  const late = stash.acquire(path(1))!;
  time = 5000;
  late.release(raster);
  for (let i = 0; i < 3; i++) assert.equal(stash.acquire(path(i))!.blob, undefined);
});

test("oldest offscreen entries are evicted at 128; taking and returning moves a path to the back", t => {
  const stash = createPreviewStash();
  t.after(stash.reset);
  for (let i = 0; i < 128; i++) stash.acquire(path(i))!.release(raster);
  const first = stash.acquire(path(0))!;
  assert.equal(first.blob, raster);
  first.release(raster);
  stash.acquire(path(128))!.release(raster);
  assert.equal(stash.acquire(path(1))!.blob, undefined);
  assert.equal(stash.acquire(path(0))!.blob, raster);
  assert.equal(stash.acquire(path(128))!.blob, raster);
});

test("byte budget counts replacements once and rejects empty or oversized blobs without eviction", t => {
  const stash = createPreviewStash();
  t.after(stash.reset);
  const half = new Blob([new Uint8Array(4 * 1024 * 1024)]);
  const duplicate = stash.acquire(path(1))!;
  stash.acquire(path(1))!.release(raster);
  duplicate.release(half);
  stash.acquire(path(2))!.release(half);
  stash.acquire(path(3))!.release(new Blob([half, half, raster]));
  stash.acquire(path(4))!.release(new Blob());
  assert.equal(stash.acquire(path(3))!.blob, undefined);
  assert.equal(stash.acquire(path(4))!.blob, undefined);
  const hit = stash.acquire(path(1))!;
  assert.equal(hit.blob, half);
  hit.release(half);
  stash.acquire(path(5))!.release(raster);
  assert.equal(stash.acquire(path(2))!.blob, undefined);
  assert.equal(stash.acquire(path(1))!.blob, half);
  assert.equal(stash.acquire(path(5))!.blob, raster);
});
