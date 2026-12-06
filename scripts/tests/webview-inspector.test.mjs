import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:http";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { waitForDecodedPreviews } from "../otter-canvas-ui-smoke/PreviewCycles.mjs";

const inspector = fileURLToPath(new URL("../Inspect-LoomWebView.mjs", import.meta.url));
const inspect = (port) => promisify(execFile)(process.execPath, [
  inspector, "--debug-port", String(port), "--probe", "display",
], { timeout: 8000, windowsHide: true });

async function listen(t, handler) {
  const server = createServer(handler);
  const sockets = new Set();
  server.on("connection", (socket) => {
    sockets.add(socket);
    socket.once("close", () => sockets.delete(socket));
  });
  server.listen(0, "127.0.0.1");
  t.after(async () => {
    for (const socket of sockets) socket.destroy();
    await new Promise((resolve) => server.close(resolve));
  });
  await once(server, "listening");
  return { server, port: server.address().port };
}

const pageUrl = "http://tauri.localhost/";
const socketPath = "/devtools/page/ABCDEF0123456789ABCDEF0123456789";
const target = (port, url = pageUrl, path = socketPath) => ({
  type: "page", url, webSocketDebuggerUrl: `ws://127.0.0.1:${port}${path}`,
});

test("display probe uses the discovered page on the requested loopback port", async (t) => {
  const { server, port } = await listen(t, (req, res) => {
    assert.equal(req.url, "/json/list");
    res.end(JSON.stringify([
      target(port, "http://tauri.localhost.invalid/", "/devtools/page/FEDCBA9876543210FEDCBA9876543210"),
      target(port),
    ]));
  });
  server.on("upgrade", (req, socket) => {
    assert.equal(req.url, socketPath);
    let replied = false;
    socket.on("error", (error) => {
      // The CLI exits after flushing stdout, not after a WebSocket close handshake.
      if (!replied || error.code !== "ECONNRESET") throw error;
    });
    const accept = createHash("sha1")
      .update(`${req.headers["sec-websocket-key"]}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`)
      .digest("base64");
    socket.write("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n"
      + `Connection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
    socket.once("data", () => {
      const reply = Buffer.from(JSON.stringify({ id: 1, result: { result: { value: "hidden" } } }));
      replied = true;
      socket.write(Buffer.concat([Buffer.from([0x81, reply.length]), reply]));
    });
  });
  assert.equal((await inspect(port)).stdout.trim(), "hidden");
});

test("discovery and WebSocket cannot redirect away from the nominated CDP listener", async (t) => {
  let unexpectedRequests = 0;
  const other = await listen(t, (_req, res) => {
    unexpectedRequests++;
    res.end();
  });
  let mode = "discovery-redirect";
  const { server, port } = await listen(t, (_req, res) => {
    if (mode === "discovery-redirect") {
      res.writeHead(302, { Location: `http://127.0.0.1:${other.port}/json/list` });
      res.end();
      return;
    }
    res.end(JSON.stringify([target(mode === "different-port" ? other.port : port)]));
  });
  server.on("upgrade", (_req, socket) => {
    socket.end("HTTP/1.1 302 Found\r\nConnection: close\r\n"
      + `Location: http://127.0.0.1:${other.port}${socketPath}\r\nContent-Length: 0\r\n\r\n`);
  });
  await assert.rejects(inspect(port), { stderr: /fetch failed/ });
  mode = "different-port";
  await assert.rejects(inspect(port), { stderr: /must use the requested loopback port/ });
  mode = "websocket-redirect";
  await assert.rejects(inspect(port), { stderr: /CDP WebSocket failed to open/ });
  assert.equal(unexpectedRequests, 0);
});

test("preview checks compare fixture metadata locally without putting it into CDP", async () => {
  const fixture = [
    { id: "local-fixture-identity", width: 1920, height: 1080, failed: false },
    { id: "local-failure-identity", failed: true },
  ];
  const image = { hasImage: true, complete: true, width: 1920, height: 1080 };
  const failed = { hasImage: false, failed: true };
  const snapshot = (first, second) => [[fixture[0].id, first], [fixture[1].id, second]];
  await waitForDecodedPreviews(null, (_client, expression, timeout, ready) => {
    assert.doesNotMatch(expression, /local-fixture-identity|local-failure-identity|1920|1080/);
    assert.equal(timeout, 60000);
    assert.equal(ready(null), false);
    assert.ok(!ready(snapshot({ ...image, width: 960 }, failed)));
    assert.ok(!ready(snapshot(image, { ...failed, hasImage: true })));
    assert.ok(!ready(snapshot(image, { ...failed, failed: false })));
    assert.equal(ready(snapshot(image, failed)), true);
  }, fixture);
});
