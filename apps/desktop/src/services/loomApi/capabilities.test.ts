import assert from "node:assert/strict";
import test from "node:test";

import {
  approveCapabilityPermissions,
  disableCapability,
  enableCapability,
  getCapabilityCatalog,
  installCatalogCapability,
  installLocalCapability,
  listCapabilityGrants,
  listCapabilityPlugins,
  rollbackCapability,
  uninstallCapability,
  upgradeCapability,
} from "./capabilities.ts";

const jsonResponse = (value: unknown) => new Response(JSON.stringify(value), {
  status: 200,
  headers: { "content-type": "application/json" },
});

test("capability client exposes the complete explicit lifecycle", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => { globalThis.fetch = originalFetch; });
  const requests: Array<{ url: string; method: string; body: unknown }> = [];
  const qualifiedId = "publisher.example/text-tools";
  const digestV1 = "1".repeat(64);
  const digestV2 = "2".repeat(64);
  const plugin = {
    qualifiedId,
    publisherId: "publisher.example",
    packageId: "text-tools",
    name: "Text Tools",
    description: "",
    enabledIntent: false,
    status: "installed_disabled",
    runtimeFailures: { count: 0 },
    requestedPermissions: [],
    versions: [],
  };
  globalThis.fetch = async (input, init) => {
    const path = new URL(String(input)).pathname;
    const body = init?.body ? JSON.parse(String(init.body)) : null;
    requests.push({ url: String(input), method: init?.method ?? "GET", body });
    if (path.endsWith("/catalog/install")) {
      return jsonResponse({ package: { qualifiedId, version: "2.0.0", digest: digestV2 } });
    }
    if (path.endsWith("/install")) {
      return jsonResponse({ package: { qualifiedId, version: "1.0.0", digest: digestV1 } });
    }
    return jsonResponse({ plugin });
  };
  const baseUrl = "http://127.0.0.1:46321";

  await installLocalCapability(baseUrl, "data:application/zip;base64,AA==");
  await approveCapabilityPermissions(baseUrl, qualifiedId, digestV1, ["hook.notice.show"]);
  await enableCapability(baseUrl, qualifiedId, digestV1);
  await disableCapability(baseUrl, qualifiedId);
  await installCatalogCapability(baseUrl, qualifiedId);
  await approveCapabilityPermissions(baseUrl, qualifiedId, digestV2, [
    "hook.notice.show",
    "hook.unit.attachments.read",
  ]);
  await upgradeCapability(baseUrl, qualifiedId, digestV2);
  await rollbackCapability(baseUrl, qualifiedId);
  await uninstallCapability(baseUrl, qualifiedId);

  const installPath = `${baseUrl}/v1/capability-plugins`;
  const pluginPath = `${installPath}/publisher.example%2Ftext-tools`;
  assert.deepEqual(requests, [
    { url: `${installPath}/install`, method: "POST", body: { zipBase64: "data:application/zip;base64,AA==" } },
    { url: `${pluginPath}/approve`, method: "POST", body: { digest: digestV1, permissions: ["hook.notice.show"] } },
    { url: `${pluginPath}/enable`, method: "POST", body: { digest: digestV1 } },
    { url: `${pluginPath}/disable`, method: "POST", body: {} },
    { url: `${installPath}/catalog/install`, method: "POST", body: { qualifiedId } },
    { url: `${pluginPath}/approve`, method: "POST",
      body: { digest: digestV2, permissions: ["hook.notice.show", "hook.unit.attachments.read"] } },
    { url: `${pluginPath}/upgrade`, method: "POST", body: { digest: digestV2 } },
    { url: `${pluginPath}/rollback`, method: "POST", body: {} },
    { url: `${pluginPath}/uninstall`, method: "POST", body: {} },
  ]);
});

test("missing grant evidence is not an empty grant list", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => { globalThis.fetch = originalFetch; });
  for (const grants of [undefined, {}, [null], [{ qualifiedId: "a", packageDigest: "b", permissions: "x" }]]) {
    globalThis.fetch = async () => jsonResponse({ grants });
    await assert.rejects(listCapabilityGrants("http://127.0.0.1:46321"));
  }
});

test("malformed catalog or plugin records fail only their respective read", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => { globalThis.fetch = originalFetch; });
  const baseUrl = "http://127.0.0.1:46321";
  for (const item of [null, {}, { compatible: true, entry: { qualifiedId: "neuro.official/ocr" } }]) {
    globalThis.fetch = async () => jsonResponse({ configured: true, packages: [item], plugins: [item] });
    await assert.rejects(getCapabilityCatalog(baseUrl));
    await assert.rejects(listCapabilityPlugins(baseUrl));
  }
});

test("capability clients normalize absent list fields", async (context) => {
  const originalFetch = globalThis.fetch;
  context.after(() => { globalThis.fetch = originalFetch; });
  globalThis.fetch = async (input) => {
    const path = new URL(String(input)).pathname;
    if (path.endsWith("/catalog")) return jsonResponse({ configured: false });
    return jsonResponse({});
  };

  assert.deepEqual(await listCapabilityPlugins("http://127.0.0.1:46321"), {
    plugins: [],
    diskBytesByPlugin: {},
  });
  assert.deepEqual(await getCapabilityCatalog("http://127.0.0.1:46321"), {
    configured: false,
    packages: [],
  });
});
