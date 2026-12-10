import assert from "node:assert/strict";

// Keep in sync with the qwen25-15b entry in daemon's download_catalog.rs.
export const recommendedModelFile = "qwen2.5-1.5b-instruct-q4_k_m.gguf";

export function runtimeReceipt(job) {
  assert(job?.state === "completed", "runtime download did not complete");
  return { state: "completed" };
}

export function modelReceipt(job) {
  assert(job?.state === "completed", "model download did not complete");
  assert(job.file === recommendedModelFile, "downloaded model does not match the acceptance catalog entry");
  return { state: "completed", file: recommendedModelFile };
}

export function verifiedDownloadReceipt(receipt) {
  return { runtime: runtimeReceipt(receipt?.runtime), model: modelReceipt(receipt?.model) };
}
