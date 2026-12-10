import assert from "node:assert/strict";
import test from "node:test";
import {
  changeLocalArtConsent,
  declaresOtterExecution,
  previewLocalArtConsent,
  type LocalArtConsentPreview,
} from "./localArtConsent.ts";

test("Local Art consent uses an exact version, digest and revision without sending requested permissions", async (t) => {
  const baseUrl = "http://127.0.0.1:18770";
  const scope: LocalArtConsentPreview = {
    artId: "test.publisher/art",
    artVersion: "1.2.3",
    packageDigest: "a".repeat(64),
    revision: 3,
    approvalDurationMs: 86_400_000,
    supportsPermanentApproval: true,
    permissions: ["loom_service"],
    services: ["art-action:read"],
    approvals: [],
  };
  const calls: unknown[] = [];
  t.mock.method(globalThis, "fetch", (url: string, init: RequestInit) => {
    calls.push([url.replace(baseUrl, ""), init.method, JSON.parse(String(init.body))]);
    return Promise.resolve(Response.json(url.endsWith("/preview") ? scope : { revision: 4 }));
  });
  const preview = await previewLocalArtConsent(baseUrl, scope.artId);
  assert.deepEqual(preview, scope);
  const decision = {
    artId: scope.artId, artVersion: scope.artVersion, packageDigest: scope.packageDigest,
    deviceId: "device-a", expectedRevision: scope.revision,
  };
  assert.deepEqual(await changeLocalArtConsent(baseUrl, preview, "device-a", "allow", "public-key"), { revision: 4 });
  await changeLocalArtConsent(baseUrl, preview, "device-a", "allow_until_revoked", "public-key");
  await changeLocalArtConsent(baseUrl, preview, "device-a", "revoke");
  assert.deepEqual(calls, [
    ["/v1/art/local/approvals/preview", "POST", { artId: scope.artId }],
    ["/v1/art/local/approvals/change", "POST", { ...decision, decision: "allow", expectedDevicePublicKey: "public-key" }],
    ["/v1/art/local/approvals/change", "POST", { ...decision, decision: "allow_until_revoked", expectedDevicePublicKey: "public-key" }],
    ["/v1/art/local/approvals/change", "POST", { ...decision, decision: "revoke" }],
  ]);
  assert.equal(declaresOtterExecution(null), false);
  assert.equal(declaresOtterExecution({ art: {} }), false);
  assert.equal(declaresOtterExecution({ otterExecution: {} }), true);
});
