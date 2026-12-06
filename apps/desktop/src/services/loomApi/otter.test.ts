// Desktop export of a canvas workflow to Otter.
import assert from "node:assert/strict";
import test from "node:test";

import { saveOtterCanvasWorkflow } from "../loomApi.ts";

test("saveOtterCanvasWorkflow sends the selected node export request to the daemon", async (context) => {
  const requests: { path: string; method: string; body: unknown }[] = [];
  context.mock.method(globalThis, "fetch", async (url: string, init: RequestInit) => {
    requests.push({ path: new URL(url).pathname, method: String(init.method), body: JSON.parse(String(init.body)) });
    return Response.json({ workflow: { id: "wf-hook", name: "Otter Export" } });
  });
  const base = "http://127.0.0.1:18770";
  await saveOtterCanvasWorkflow(base, {
    workflowId: "wf/hook",
    selectedNodeId: "capture",
    workflowName: "Otter Export",
    target: "  device:otter  ",
  });
  await saveOtterCanvasWorkflow(base, {
    workflowId: "wf-hook",
    selectedNodeId: "capture",
    target: "  ",
  });
  assert.deepEqual(requests, [
    { path: "/v1/hook-bridge/canvas/workflows/wf%2Fhook", method: "PUT", body: {
      selectedNodeId: "capture", workflowName: "Otter Export", target: "device:otter",
    } },
    { path: "/v1/hook-bridge/canvas/workflows/wf-hook", method: "PUT", body: {
      selectedNodeId: "capture", workflowName: "wf-hook",
    } },
  ]);
});
