import assert from "node:assert/strict";
import test from "node:test";
import { fitsThumbnail, nativePreviewBlob, paintThumbnail, pngThumbnailSize, thumbnailSource } from "./otterCanvasThumbnail.ts";

// Only a chunk-layout fixture. The Chromium suite exercises actual PNG decoding.
function png(width = 2048, height = 1024, chunks = ["IDAT", "IEND"]) {
  const bytes = new ArrayBuffer(33 + chunks.reduce((n, type) => n + (type === "IEND" ? 12 : 13), 0));
  const view = new DataView(bytes);
  [0x89504e47, 0x0d0a1a0a, 13, 0x49484452, width, height].forEach((n, i) => view.setUint32(i * 4, n));
  let offset = 33;
  for (const type of chunks) {
    const length = type === "IEND" ? 0 : 1;
    view.setUint32(offset, length);
    [...type].forEach((ch, i) => view.setUint8(offset + 4 + i, ch.charCodeAt(0)));
    offset += 12 + length;
  }
  return bytes;
}

test("physical pixel demand respects CSS minimum size and display density", () => {
  assert.ok(fitsThumbnail(128, 64, 2));
  assert.ok(!fitsThumbnail(128.1, 64, 2));
  assert.ok(!fitsThumbnail(80, 256, 1.25));
  assert.ok(!fitsThumbnail(2, 1, 12));
  assert.ok(!fitsThumbnail(NaN, 10, 1));
});

test("only large, bounded, orientation-free static PNG gets a proportional thumbnail", () => {
  assert.deepEqual(pngThumbnailSize(png()), { width: 256, height: 128 });
  assert.deepEqual(pngThumbnailSize(png(1080, 1920)), { width: 144, height: 256 });
  for (const [w, h] of [[0, 1024], [512, 512], [8192, 4096], [16000, 128], [8192, 200]]) {
    assert.equal(pngThumbnailSize(png(w, h)), null);
  }
  for (const chunks of [["acTL", "IDAT", "IEND"], ["IDAT", "eXIf", "IEND"], ["IEND"], ["IDAT"],
    [...Array<string>(1023).fill("tEXt"), "IDAT", "IEND"]]) {
    assert.equal(pngThumbnailSize(png(2048, 1024, chunks)), null);
  }
  const bytes = png();
  for (let n = 0; n < bytes.byteLength; n++) assert.equal(pngThumbnailSize(bytes.slice(0, n)), null);
  new DataView(bytes).setUint32(33, 0xffffffff);
  assert.equal(pngThumbnailSize(bytes), null);
  assert.equal(pngThumbnailSize(new ArrayBuffer(100)), null);
});

test("cancelling queued and active thumbnails preserves the two-decode limit and closes abandoned bitmaps", async t => {
  const old = globalThis.createImageBitmap;
  const finish: Array<(width?: number) => void> = [];
  const results: string[] = [];
  let closed = 0, transferred = 0;
  Reflect.set(globalThis, "createImageBitmap", () => new Promise(resolve => {
    finish.push((width = 256) => resolve({ width, height: 128, close() { closed++; } }));
  }));
  t.after(() => {
    if (old) Reflect.set(globalThis, "createImageBitmap", old);
    else Reflect.deleteProperty(globalThis, "createImageBitmap");
  });
  const blob = nativePreviewBlob(png());
  const source = thumbnailSource(blob)!;
  assert.equal(source.blob, blob);
  const submit = (name: string) => {
    const canvas = { getContext: () => ({ transferFromImageBitmap() { transferred++; } }) } as unknown as HTMLCanvasElement;
    return paintThumbnail(canvas, source, ok => results.push(`${name}:${ok}`));
  };
  const cancelActive = submit("active");
  submit("ok");
  const cancelQueued = submit("queued");
  submit("ignored-resize");
  cancelActive();
  cancelQueued();
  assert.equal(finish.length, 2);
  finish[0]();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(finish.length, 3);
  assert.equal(closed, 1);
  assert.equal(transferred, 0);
  finish[1]();
  finish[2](2048);
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(results, ["ok:true", "ignored-resize:false"]);
  assert.equal(transferred, 1);
  assert.equal(closed, 2);
});
