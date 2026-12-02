// Framework route, deduplication, browser fallback, error, and Tauri contracts.
import assert from "node:assert/strict";
import test from "node:test";

import {
  installCatalogFramework,
  installFrameworkPackage,
  listFrameworks,
  uninstallFramework,
  upgradeFrameworkPackage,
} from "../loomApi.ts";

test("framework helpers call the framework management routes", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => {
    globalThis.fetch = originalFetch;
  });

  const seen: Array<{ method: string; path: string; body: string }> = [];

  globalThis.fetch = (async (input: string | URL | Request, init?: RequestInit) => {
    const value = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const path = new URL(value).pathname;
    const method = String(init?.method ?? "GET").toUpperCase();
    const body = String(init?.body ?? "");
    seen.push({ method, path, body });

    if (method === "GET" && path === "/v1/frameworks") {
      return new Response(JSON.stringify({
        frameworks: [
          {
            id: "process",
            qualifiedId: "neuro.official/process",
            name: "Python Art Framework",
            description: "Runs Python Arts; requires Python runtime.",
            installed: false,
            enabled: false,
            ready: false,
            readyDetail: "Not installed",
          },
          {
            id: "process",
            qualifiedId: "neuro.official/process",
            name: "Python Art Framework",
            description: "Runs Python Arts; requires Python runtime.",
            installed: true,
            enabled: true,
            ready: true,
            readyDetail: "Installed",
            version: "0.1.0",
          },
        ],
      }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    }

    if (method === "POST" && path === "/v1/frameworks/install") {
      return new Response(JSON.stringify({
        framework: {
          id: "process",
          name: "Python Art Framework",
          description: "Runs Python Arts; requires Python runtime.",
          installed: true,
          ready: true,
          readyDetail: "Installed runtime: C:\\runtime\\python.exe",
        },
      }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    }

    if (method === "POST" && path === "/v1/frameworks/process/uninstall") {
      return new Response(JSON.stringify({
        framework: {
          id: "process",
          name: "Python Art Framework",
          description: "Runs Python Arts; requires Python runtime.",
          installed: false,
          ready: false,
          readyDetail: "Not installed",
        },
      }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    }

    if (method === "POST" && path === "/v1/frameworks/publisher.alpha%2Fshared/upgrade") {
      return Response.json({
        framework: {
          id: "shared",
          qualifiedId: "publisher.alpha/shared",
          name: "Shared Framework",
          description: "Publisher qualified fixture",
          installed: true,
          ready: true,
          readyDetail: "ready",
        },
      });
    }

    throw new Error(`Unexpected framework path: ${method} ${path}`);
  }) as typeof fetch;

  const frameworks = await listFrameworks("http://127.0.0.1:18771");
  const installed = await installFrameworkPackage("http://127.0.0.1:18771", "UEs=");
  const uninstalled = await uninstallFramework("http://127.0.0.1:18771", "process");
  const qualified = await upgradeFrameworkPackage(
    "http://127.0.0.1:18771",
    "publisher.alpha/shared",
    "UEs=",
  );

  assert.equal(frameworks.length, 1);
  assert.equal(frameworks[0]?.id, "process");
  assert.equal(frameworks[0]?.installed, true);
  assert.equal(installed?.installed, true);
  assert.equal(installed?.ready, true);
  assert.equal(uninstalled?.installed, false);
  assert.equal(qualified?.qualifiedId, "publisher.alpha/shared");
  assert.deepEqual(
    seen.map((entry) => `${entry.method} ${entry.path}`),
    [
      "GET /v1/frameworks",
      "POST /v1/frameworks/install",
      "POST /v1/frameworks/process/uninstall",
      "POST /v1/frameworks/publisher.alpha%2Fshared/upgrade",
    ],
  );
  assert.deepEqual(JSON.parse(seen[1].body), { zipBase64: "UEs=" });
  assert.equal(seen[2]?.body, "{}");
  assert.deepEqual(JSON.parse(seen[3].body), { zipBase64: "UEs=" });
});

test("framework install surfaces the daemon error message in browser mode", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => {
    globalThis.fetch = originalFetch;
  });

  globalThis.fetch = (async () => Response.json({
    error: {
      code: "framework_install_failed",
      message: "framework package signature is invalid",
    },
  }, { status: 500 })) as typeof fetch;

  await assert.rejects(
    installFrameworkPackage("http://127.0.0.1:18771", "UEs="),
    /HTTP 500.*signature is invalid/,
  );
});

test("framework listing deduplicates canonical identities without merging publishers", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => {
    globalThis.fetch = originalFetch;
  });

  const framework = (qualifiedId: string) => ({
    id: "shared",
    qualifiedId,
    name: "Shared",
    description: "",
    installed: true,
    enabled: true,
    ready: true,
    readyDetail: "ready",
  });
  globalThis.fetch = (async () => Response.json({
    frameworks: [
      framework("publisher.alpha/shared"),
      framework("publisher.alpha/shared"),
      framework("publisher.beta/shared"),
    ],
  })) as typeof fetch;

  const frameworks = await listFrameworks("http://127.0.0.1:18771");

  assert.deepEqual(
    frameworks.map((entry) => entry.qualifiedId),
    ["publisher.alpha/shared", "publisher.beta/shared"],
  );
});

test("Tauri framework installs upload only the selected ZIP through authenticated daemon IPC", async (context) => {
  const globals = globalThis;
  const originalFetch = globals.fetch;
  const hadWindow = Reflect.has(globals, "window");
  const originalWindow: unknown = Reflect.get(globals, "window");
  const hadIsTauri = Reflect.has(globals, "isTauri");
  const originalIsTauri: unknown = Reflect.get(globals, "isTauri");
  const hadInternals = Reflect.has(globals, "__TAURI_INTERNALS__");
  const originalInternals: unknown = Reflect.get(globals, "__TAURI_INTERNALS__");
  context.after(() => {
    globals.fetch = originalFetch;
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

  let fetchCalls = 0;
  globals.fetch = (async () => {
    fetchCalls += 1;
    return Response.json({ framework: { id: "process", installed: true } });
  }) as typeof fetch;
  Reflect.set(globals, "window", globals);
  Reflect.set(globals, "isTauri", true);
  let invokeCalls = 0;
  Reflect.set(globals, "__TAURI_INTERNALS__", {
    invoke: async (command: string, args: Record<string, unknown>) => {
      invokeCalls += 1;
      assert.equal(command, "post_loom_daemon_json");
      assert.equal(args.baseUrl, "http://127.0.0.1:18771");
      if (invokeCalls === 3) {
        assert.equal(args.path, "/v1/frameworks/workflow/install");
        assert.deepEqual(args.body, {});
        return { framework: { id: "workflow", installed: true } };
      }
      assert.equal(args.path, "/v1/frameworks/install");
      if (invokeCalls === 1) {
        assert.deepEqual(args.body, { zipBase64: "UEs=" });
        return { framework: { id: "cloud_api", installed: true, ready: true } };
      }
      assert.deepEqual(args.body, { zipBase64: "AAAA" });
      throw "framework `process` package checksum mismatch";
    },
  });

  const installed = await installFrameworkPackage("http://127.0.0.1:18771", "UEs=");
  assert.equal(installed?.id, "cloud_api");
  assert.equal(installed?.ready, true);

  await assert.rejects(
    installFrameworkPackage("http://127.0.0.1:18771", "AAAA"),
    (error: unknown) => {
      assert.ok(error instanceof Error);
      assert.match(error.message, /checksum mismatch/);
      return true;
    },
  );
  assert.equal((await installCatalogFramework("http://127.0.0.1:18771", "workflow")).id, "workflow");
  assert.equal(invokeCalls, 3);
  assert.equal(fetchCalls, 0);
});
