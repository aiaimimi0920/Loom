// Transport response limits, preview URL confinement, and Tauri failure contracts.
import assert from "node:assert/strict";
import test from "node:test";

import { uiTextFor } from "../../i18n/index.ts";
import { getLoomDaemonJson, loadOtterCanvasPreview } from "../loomApi.ts";

test("browser Otter previews stay on the configured daemon preview route", async () => {
  const preview = await loadOtterCanvasPreview(
    "http://127.0.0.1:18765",
    "/v1/hook-bridge/canvas/nodes/node-1/preview",
  );

  assert.equal(
    preview,
    "http://127.0.0.1:18765/v1/hook-bridge/canvas/nodes/node-1/preview",
  );
  await assert.rejects(
    loadOtterCanvasPreview("http://127.0.0.1:18765", "https://attacker.test/preview"),
    /outside the preview route/,
  );
  await assert.rejects(
    loadOtterCanvasPreview(
      "http://127.0.0.1:18765",
      "/v1/hook-bridge/canvas/nodes/../../../admin/preview",
    ),
    /outside the preview route/,
  );
});

test("native previews pass the original bytes and never fall back to a URL on failure", async (context) => {
  const globals = globalThis;
  const hadWindow = Reflect.has(globals, "window");
  const originalWindow: unknown = Reflect.get(globals, "window");
  const hadIsTauri = Reflect.has(globals, "isTauri");
  const originalIsTauri: unknown = Reflect.get(globals, "isTauri");
  const hadInternals = Reflect.has(globals, "__TAURI_INTERNALS__");
  const originalInternals: unknown = Reflect.get(globals, "__TAURI_INTERNALS__");
  context.after(() => {
    for (const [name, existed, value] of [
      ["window", hadWindow, originalWindow],
      ["isTauri", hadIsTauri, originalIsTauri],
      ["__TAURI_INTERNALS__", hadInternals, originalInternals],
    ] as const) {
      if (existed) {
        Reflect.set(globals, name, value);
      } else {
        Reflect.deleteProperty(globals, name);
      }
    }
  });

  Reflect.set(globals, "window", globals);
  Reflect.set(globals, "isTauri", true);
  let reply: () => Promise<unknown> = async () => { throw new Error("preview denied"); };
  Reflect.set(globals, "__TAURI_INTERNALS__", { invoke: () => reply() });

  await assert.rejects(
    loadOtterCanvasPreview(
      "http://127.0.0.1:18765",
      "/v1/hook-bridge/canvas/nodes/node-1/preview",
    ),
    /preview denied/,
  );
  const load = () => loadOtterCanvasPreview("http://127.0.0.1:18765", "/v1/hook-bridge/canvas/nodes/node-1/preview");
  const bytes = Uint8Array.of(0xff, 0xd8, 0xff, 0x00).buffer;
  reply = async () => bytes;
  assert.equal(await load(), bytes);
  reply = async () => "https://invalid.example/preview";
  await assert.rejects(load(), /Invalid native raster response/);
});

test("daemon JSON preserves UTF-8 in a single view and across a split character", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => {
    globalThis.fetch = originalFetch;
  });
  const value = { name: uiTextFor("zh-Hans", "settings.pinInteraction.applied") };
  const bytes = new TextEncoder().encode(`!${JSON.stringify(value)}!`).subarray(1, -1);
  const split = bytes.findIndex((byte) => (byte & 0xc0) === 0x80);
  assert.ok(split > 0, "fixture must contain a UTF-8 continuation byte");
  for (const chunks of [[bytes], [bytes.subarray(0, split), bytes.subarray(split)]]) {
    globalThis.fetch = (async () => new Response(new ReadableStream<Uint8Array>({
      start(controller) {
        for (const chunk of chunks) controller.enqueue(chunk);
        controller.close();
      },
      cancel() {
        assert.fail("valid responses must be consumed");
      },
    }))) as typeof fetch;
    assert.deepEqual(await getLoomDaemonJson("http://127.0.0.1:18765", "/v1/valid"), value);
  }
});

test("daemon JSON rejects a declared response larger than the transport limit", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => {
    globalThis.fetch = originalFetch;
  });
  for (const status of [200, 500]) {
    let cancellations = 0;
    let finish!: () => void;
    const pending = new Promise<void>((resolve) => { finish = resolve; });
    context.after(() => finish());
    const stream = new ReadableStream<Uint8Array>({
      cancel() {
        cancellations++;
        if (status === 500) throw new Error("broken stream");
        return pending;
      },
    });
    globalThis.fetch = (async () => new Response(stream, {
      status,
      headers: { "Content-Length": String(16 * 1024 * 1024 + 1) },
    })) as typeof fetch;
    await assert.rejects(
      getLoomDaemonJson("http://127.0.0.1:18765", "/v1/oversized"),
      status === 200 ? /exceeded the 16777216-byte limit/ : /returned HTTP 500$/,
    );
    assert.equal(cancellations, 1);
    assert.equal(stream.locked, false);
  }
});

test("daemon JSON rejects a streamed response larger than the transport limit", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => {
    globalThis.fetch = originalFetch;
  });
  let cancellations = 0;
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(new Uint8Array(8 * 1024 * 1024));
      controller.enqueue(new Uint8Array(8 * 1024 * 1024));
      controller.enqueue(new Uint8Array(1));
    },
    cancel() {
      cancellations++;
      throw new Error("failed cancellation");
    },
  });
  globalThis.fetch = (async () => new Response(stream)) as typeof fetch;

  await assert.rejects(
    getLoomDaemonJson("http://127.0.0.1:18765", "/v1/streamed-oversized"),
    /exceeded the 16777216-byte limit/,
  );
  assert.equal(cancellations, 1);
  assert.equal(stream.locked, false);
});

test("daemon HTTP errors truncate untrusted response details", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => {
    globalThis.fetch = originalFetch;
  });
  const detail = `${"x".repeat(3_000)}-untrusted-tail`;
  globalThis.fetch = (async () => Response.json({
    error: { message: detail },
  }, { status: 500 })) as typeof fetch;

  await assert.rejects(
    getLoomDaemonJson("http://127.0.0.1:18765", "/v1/error"),
    (error: unknown) => {
      assert.ok(error instanceof Error);
      assert.match(error.message, /^Local Loom service request \/v1\/error returned HTTP 500: x+/);
      assert.ok(error.message.length < 2_200);
      assert.doesNotMatch(error.message, /untrusted-tail/);
      return true;
    },
  );
});
