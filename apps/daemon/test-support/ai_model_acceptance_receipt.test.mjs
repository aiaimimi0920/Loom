import assert from "node:assert/strict";
import test from "node:test";
import {
  modelReceipt, recommendedModelFile, runtimeReceipt, verifiedDownloadReceipt,
} from "./ai_model_acceptance_receipt.mjs";

const expectedDownloads = {
  runtime: { state: "completed" },
  model: { state: "completed", file: recommendedModelFile },
};

test("records only fixed completion evidence from daemon download jobs", () => {
  const job = { state: "completed", id: "example-job", message: "do not persist this", receivedBytes: 123 };
  assert.deepEqual(runtimeReceipt({ ...job, file: "runtime.zip" }), expectedDownloads.runtime);
  assert.deepEqual(modelReceipt({ ...job, file: recommendedModelFile }), expectedDownloads.model);
  assert.throws(() => runtimeReceipt({ state: "failed" }), /runtime download did not complete/);
  assert.throws(() => modelReceipt({ state: "downloading" }), /model download did not complete/);
});

test("reuses old and new receipts without copying arbitrary receipt fields", () => {
  const old = {
    runtime: { ...expectedDownloads.runtime, message: "do not copy this" },
    model: { ...expectedDownloads.model, id: "example-job" },
    verifiedStage: "do not copy this either",
  };
  assert.deepEqual(verifiedDownloadReceipt(old), expectedDownloads);
  assert.deepEqual(verifiedDownloadReceipt(expectedDownloads), expectedDownloads);
});

test("rejects incomplete or unexpected model evidence before reusing a stage", () => {
  assert.throws(() => verifiedDownloadReceipt(null), /runtime download did not complete/);
  assert.throws(() => verifiedDownloadReceipt({ runtime: expectedDownloads.runtime }), /model download did not complete/);
  for (const file of [undefined, "different.gguf", "../outside.gguf"]) {
    assert.throws(() => modelReceipt({ state: "completed", file }), /does not match the acceptance catalog/);
    assert.throws(() => verifiedDownloadReceipt({
      runtime: expectedDownloads.runtime, model: { state: "completed", file },
    }), /does not match the acceptance catalog/);
  }
});
