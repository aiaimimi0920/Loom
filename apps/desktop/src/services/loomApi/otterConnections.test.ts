import assert from "node:assert/strict";
import test from "node:test";
import {
  decideOtterConnection,
  formatLanEndpointLabel,
  isLoomLanDirty,
  isPrivateIpv4,
  loadLoomLanSettings,
  loadOtterConnections,
  resolveLoomLanPayload,
  saveLoomLanSettings,
  saveOtterConnectionPolicy,
} from "./otterConnections.ts";

test("connection policy preserves password unless explicitly changed or cleared", async (context) => {
  const sent: Record<string, unknown>[] = [];
  context.mock.method(globalThis, "fetch", async (_url: string, options: RequestInit) => {
    assert.equal(options.method, "PUT");
    sent.push(JSON.parse(String(options.body)) as Record<string, unknown>);
    return Response.json({});
  });
  const draft = { name: "Loom", discoverable: false, endpoint: null, approval: "manual" as const };
  await saveOtterConnectionPolicy("http://localhost:8765", draft);
  await saveOtterConnectionPolicy("http://localhost:8765", { ...draft, password: "" });
  assert.equal(Object.hasOwn(sent[0], "password"), false);
  assert.equal(sent[1].password, "");
  assert.equal(Object.hasOwn(sent[0], "loomId"), false);
});

test("connection decisions use the administrator API rather than a client receipt", async (context) => {
  context.mock.method(globalThis, "fetch", async (url: string, options: RequestInit) => {
    assert.equal(new URL(url).pathname, "/v1/otter/connections/decision");
    assert.deepEqual(JSON.parse(String(options.body)), { requestId: "connection-test", approve: false });
    return Response.json({ phase: "rejected" });
  });
  assert.equal((await decideOtterConnection("http://localhost:8765", "connection-test", false)).phase, "rejected");
});

test("connection list surfaces authentication errors instead of fabricating an empty list", async (context) => {
  const request = context.mock.method(globalThis, "fetch", async (url: string, options?: RequestInit) => {
    assert.equal(url, "http://localhost:8765/v1/otter/connections");
    assert.equal(options?.method ?? "GET", "GET");
    return new Response("denied", { status: 401 });
  });
  await assert.rejects(loadOtterConnections("http://localhost:8765"), /\/v1\/otter\/connections.*HTTP 401/);
  assert.equal(request.mock.callCount(), 1);
});

test("LAN approval is a current policy and preserves the explicit password update boundary", async (context) => {
  context.mock.method(globalThis, "fetch", async (url: string, options: RequestInit) => {
    assert.equal(new URL(url).pathname, "/v1/otter/connections/policy");
    assert.deepEqual(JSON.parse(String(options.body)), {
      name: "Loom",
      discoverable: false,
      endpoint: null,
      approval: "lan",
      password: "fixture-password",
    });
    return Response.json({});
  });
  await saveOtterConnectionPolicy("http://localhost:8765", {
    name: "Loom",
    discoverable: false,
    endpoint: null,
    approval: "lan",
    password: "fixture-password",
  });
});

test("LAN validation enforces RFC1918 IPv4 when enabled and preserves loopback fallback when disabled", () => {
  assert.equal(isPrivateIpv4("192.168.1.25"), true);
  assert.equal(isPrivateIpv4("10.0.0.8"), true);
  assert.equal(isPrivateIpv4("172.20.4.9"), true);
  assert.equal(isPrivateIpv4("100.64.0.10"), true);
  assert.equal(isPrivateIpv4("127.0.0.1"), false);
  assert.equal(isPrivateIpv4("198.18.0.1"), false);
  assert.equal(formatLanEndpointLabel("https://192.168.1.25:8766"), "192.168.1.25:8766");

  assert.deepEqual(resolveLoomLanPayload({ enabled: true, host: " 192.168.1.25 ", port: "8766" }), {
    ok: true,
    value: { enabled: true, host: "192.168.1.25", port: 8766 },
  });
  assert.deepEqual(resolveLoomLanPayload({ enabled: true, host: "", port: "8766" }), {
    ok: false,
    error: "privateIpv4Required",
  });
  assert.deepEqual(resolveLoomLanPayload({ enabled: false, host: "", port: "8766" }, "127.0.0.1"), {
    ok: true,
    value: { enabled: false, host: "127.0.0.1", port: 8766 },
  });
  assert.deepEqual(resolveLoomLanPayload({ enabled: false, host: "", port: "8766" }, "192.168.1.25"), {
    ok: true,
    value: { enabled: false, host: "192.168.1.25", port: 8766 },
  });
  assert.deepEqual(resolveLoomLanPayload({ enabled: false, host: "", port: "80" }), {
    ok: false,
    error: "portRange",
  });

  const view = {
    enabled: false,
    listening: false,
    host: "127.0.0.1",
    port: 8766,
    endpoint: null,
    error: null,
  };
  assert.equal(isLoomLanDirty(view, { enabled: false, host: "", port: "8766" }), false);
  assert.equal(isLoomLanDirty(view, { enabled: true, host: "", port: "8766" }), true);
});

test("LAN settings read and write hit the administrator LAN endpoint", async (context) => {
  const calls: Array<{ method: string; path: string; body: unknown }> = [];
  context.mock.method(globalThis, "fetch", async (url: string, options?: RequestInit) => {
    calls.push({
      method: options?.method ?? "GET",
      path: new URL(url).pathname,
      body: options?.body ? JSON.parse(String(options.body)) : null,
    });
    return Response.json({
      enabled: true,
      listening: true,
      host: "192.168.1.25",
      port: 8766,
      endpoint: "https://192.168.1.25:8766",
      error: null,
    });
  });
  await loadLoomLanSettings("http://localhost:8765");
  await saveLoomLanSettings("http://localhost:8765", { enabled: true, host: "192.168.1.25", port: 8766 });
  assert.deepEqual(calls, [
    { method: "GET", path: "/v1/otter/connections/lan", body: null },
    {
      method: "PUT",
      path: "/v1/otter/connections/lan",
      body: { enabled: true, host: "192.168.1.25", port: 8766 },
    },
  ]);
});
