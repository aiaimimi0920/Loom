import assert from "node:assert/strict";
import test from "node:test";
import { discoverImageModels, getImageConfig, imageAccess, type ImageConfig, saveImageAccess } from "./aiImages.ts";

const daemon = "http://127.0.0.1:46321";
const config: ImageConfig = {
  version: 1, configId: "grant-1", enabled: true, granted: true, configured: true, hasToken: true,
  channel: "gateway1", model: "image-model", timeoutSeconds: 30, allowLocalAdmin: true,
  operations: ["mask", "reference"], allowedDeviceIds: ["visible"], devices: [{ deviceId: "visible", name: "Otter" }],
  reason: null, verification: "unverified", baseUrl: "https://gateway.invalid",
  origins: { gateway1: "https://gateway.invalid", gateway2: null },
  limits: {
    maxReferences: 4, maxSide: 4096, maxImageBytes: 12582912, maxInputBytes: 25165824,
    maxOutputBytes: 33554432, formats: ["png"], maxLayers: 6, maxPromptBytes: 4096, maxDecodedBytes: 268435456,
  },
};

test("changed destinations and suspended grants never carry over image permissions", () => {
  for (const draft of [
    imageAccess(config, "gateway2"),
    imageAccess(config, "gateway1", "another-model"),
    imageAccess({ ...config, enabled: false, reason: "gateway_changed" }),
  ]) {
    assert.equal(draft.allowLocalAdmin, false);
    assert.deepEqual(draft.operations, []);
    assert.deepEqual(draft.allowedDeviceIds, []);
  }
  const draft = imageAccess({ ...config, allowedDeviceIds: ["lost", "visible"] });
  assert.equal(draft.allowLocalAdmin, true);
  assert.deepEqual(draft.operations, ["mask", "reference"]);
  assert.deepEqual(draft.allowedDeviceIds, ["visible"]);
});

test("revocation works without a gateway and sends only a revision-bound denial", async (t) => {
  const suspended: ImageConfig = {
    ...config, enabled: false, reason: "gateway_unconfigured", configured: false,
    baseUrl: null, origins: { gateway1: null, gateway2: null },
  };
  const original = globalThis.fetch;
  t.after(() => { globalThis.fetch = original; });
  let requests = 0;
  globalThis.fetch = async (input, init) => {
    requests++;
    assert.equal(String(input), daemon + "/v1/ai/images/config");
    assert.equal(init?.method, "PUT");
    const body = JSON.parse(String(init?.body));
    assert.deepEqual(body, {
      expectedConfigId: "grant-1", enabled: false, channel: "gateway1", model: "image-model",
      timeoutSeconds: 30, operations: [], allowedDeviceIds: [], allowLocalAdmin: false,
    });
    return Response.json({ ...suspended, ...body, granted: false, configId: "grant-2" });
  };
  const saved = await saveImageAccess(daemon, suspended, null);
  assert.equal(requests, 1);
  assert.equal(saved.granted, false);
  assert.equal(saved.configId, "grant-2");
});

test("unchanged revisions and wider permissions never confirm an authorization", async (t) => {
  const original = globalThis.fetch;
  t.after(() => { globalThis.fetch = original; });
  for (const response of [
    config,
    { ...config, configId: "grant-2", operations: [...config.operations, "layers"] },
    { ...config, configId: "grant-2", allowedDeviceIds: ["visible", "extra"] },
  ]) {
    globalThis.fetch = async () => Response.json(response);
    await assert.rejects(saveImageAccess(daemon, config, imageAccess(config)), /configuration changed/);
  }
});

test("unknown image contracts and malformed catalogs cannot become selectable permissions", async (t) => {
  const original = globalThis.fetch;
  t.after(() => { globalThis.fetch = original; });
  const signal = new AbortController().signal;
  for (const patch of [
    { version: 2 }, { operations: ["edit", "future"] }, { verification: "verified" },
    { origins: { gateway1: "https://key@gateway.invalid", gateway2: null } },
    { devices: [...config.devices, ...config.devices] }, { timeoutSeconds: 301 },
    { limits: { ...config.limits, maxImageBytes: -1 } }, { granted: false },
  ]) {
    globalThis.fetch = async () => Response.json({ ...config, ...patch });
    await assert.rejects(getImageConfig(daemon, signal), /Invalid image/);
  }
  for (const data of [null, [{}], [{ id: "ok" }, { id: "\n" }], Array(1025).fill({ id: "ok" })]) {
    globalThis.fetch = async () => Response.json({ data });
    await assert.rejects(discoverImageModels(daemon, "gateway1", signal), /Invalid model/);
  }
});
