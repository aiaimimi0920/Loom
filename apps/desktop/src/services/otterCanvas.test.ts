import assert from "node:assert/strict";
import test from "node:test";

import { setLanguage, uiTextFor } from "../i18n/index.ts";
import {
  buildOtterWorkflowInstantiationGraph,
  edgeEndpoints,
  fitOtterCanvas,
  getOtterCanvasRefreshTrigger,
  getOtterCanvasNodePresentation,
  otterCanvasPreviewPath,
  keepNewestOtterCanvasSnapshot,
  updateOwnedCanvasSnapshot,
  projectCanvasPortOverlays,
  retainOtterCanvasSelection,
  resolveOtterCanvasPreviewUrl,
  type OtterCanvasSnapshot,
} from "./otterCanvas.ts";
import { snapshot } from "./otterCanvas.test-fixtures.ts";

test("auto refresh waits for the daemon and retries when its online trigger changes", () => {
  assert.equal(
    getOtterCanvasRefreshTrigger({
      connectionState: "offline",
      baseUrl: "http://127.0.0.1:8765",
      refreshVersion: 0,
    }),
    null,
  );

  const onlineTrigger = getOtterCanvasRefreshTrigger({
    connectionState: "online",
    baseUrl: "http://127.0.0.1:8765",
    refreshVersion: 0,
  });
  assert.ok(onlineTrigger);
  assert.notEqual(
    onlineTrigger,
    getOtterCanvasRefreshTrigger({
      connectionState: "online",
      baseUrl: "http://127.0.0.1:8765",
      refreshVersion: 1,
    }),
  );
});

test("fits Otter nodes into a stable virtual viewport", () => {
  const layout = fitOtterCanvas(snapshot, {
    width: 1000,
    height: 620,
    padding: 32,
    minimumNodeSize: 24,
  });
  assert.equal(layout.nodes[0].x, 32);
  assert.equal(layout.nodes[0].y, 76);
  assert.equal(layout.nodes[0].width, 936);
  assert.equal(layout.nodes[0].height, 468);
});

test("keeps the previous object when revision is unchanged", () => {
  assert.equal(keepNewestOtterCanvasSnapshot(snapshot, { ...snapshot }), snapshot);
});

test("replaces the previous object when revision changes", () => {
  const next = { ...snapshot, revision: "rev-2" };
  assert.equal(keepNewestOtterCanvasSnapshot(snapshot, next), next);
});

test("retains the last valid snapshot when the daemon reports an unavailable session", () => {
  const unavailable = {
    ...snapshot,
    available: false,
    revision: "missing",
    nodes: [],
    edges: [],
  };
  assert.equal(keepNewestOtterCanvasSnapshot(snapshot, unavailable), snapshot);
  assert.equal(keepNewestOtterCanvasSnapshot(null, unavailable), unavailable);
});

test("canvas revisions and offline fallback do not cross daemon or target identities", () => {
  const first = updateOwnedCanvasSnapshot(null, "daemon-a", snapshot);
  assert.equal(updateOwnedCanvasSnapshot(first, "daemon-a", { ...snapshot }), first);
  const other = { ...snapshot, nodes: [] };
  assert.equal(updateOwnedCanvasSnapshot(first, "daemon-b", other).snapshot, other);
  const unavailable = { ...other, available: false };
  assert.equal(updateOwnedCanvasSnapshot(first, "daemon-b", unavailable).snapshot, unavailable);
  assert.equal(keepNewestOtterCanvasSnapshot(unavailable, other), other);
});

test("resolves preview paths against the daemon origin", () => {
  assert.equal(
    resolveOtterCanvasPreviewUrl("http://127.0.0.1:8765/", snapshot.nodes[0]),
    "http://127.0.0.1:8765/v1/hook-bridge/canvas/nodes/capture/preview",
  );
});

test("restores a saved Otter canvas as a desktop instantiation graph", () => {
  const graph = buildOtterWorkflowInstantiationGraph({
    ...snapshot,
    nodes: [
      snapshot.nodes[0],
      {
        id: "resize",
        kind: "art",
        label: "Resize",
        artId: "resize-art",
        x: 640,
        y: 220,
        width: 260,
        height: 180,
        previewAvailable: false,
        previewUrl: null,
        status: "ready",
        minified: true,
        crop: null,
        opacity: 0.75,
        params: { width: 512 },
      },
    ],
    edges: [{
      id: "capture-resize",
      sourceNodeId: "capture",
      sourcePortId: "output_image",
      targetNodeId: "resize",
      targetPortId: "image",
    }],
  }, "http://127.0.0.1:8765");

  assert.deepEqual(graph.nodes[0], {
    id: "capture",
    type: "sticker",
    position: { x: 100, y: 200 },
    measured: { width: 500, height: 250 },
    data: {
      label: "Screenshot node",
      w: 500,
      h: 250,
      params: {},
      src: "http://127.0.0.1:8765/v1/hook-bridge/canvas/nodes/capture/preview",
      previewSrc: "http://127.0.0.1:8765/v1/hook-bridge/canvas/nodes/capture/preview",
      minified: false,
      opacityNormal: 1,
      opacityMini: 1,
    },
  });
  assert.deepEqual(graph.nodes[1], {
    id: "resize",
    type: "artNode",
    position: { x: 640, y: 220 },
    measured: { width: 260, height: 180 },
    data: {
      artId: "resize-art",
      label: "Resize",
      w: 260,
      h: 180,
      params: { width: 512 },
      minified: true,
      opacityNormal: 0.75,
      opacityMini: 0.75,
    },
  });
  assert.deepEqual(graph.edges, [{
    id: "capture-resize",
    source: "capture",
    target: "resize",
    sourceHandle: "output_image",
    targetHandle: "image",
  }]);
});

test("does not resolve unavailable previews", () => {
  assert.equal(
    resolveOtterCanvasPreviewUrl("http://127.0.0.1:8765/", {
      ...snapshot.nodes[0],
      previewAvailable: false,
    }),
    null,
  );
});

test("art error nodes surface execution failure instead of reusing the preview image", () => {
  const presentation = getOtterCanvasNodePresentation(
    {
      ...snapshot.nodes[0],
      id: "failed-art",
      kind: "art",
      artId: "cloud-upscale",
      status: "error",
      errorMessage: "Quota exceeded (HTTP 402)",
      previewAvailable: true,
      previewUrl: "/v1/hook-bridge/canvas/nodes/failed-art/preview",
    },
    { hasResolvedPreview: true, previewFailed: false },
  );

  assert.deepEqual(presentation, {
    showPreviewImage: false,
    placeholderText: "Execution failed",
    detailText: "Quota exceeded (HTTP 402)",
    placeholderTone: "error",
  });
});

test("the same preview URL becomes eligible again when an Art recovers", () => {
  const ready = { ...snapshot.nodes[0], kind: "art" as const, status: "ready" as const,
    previewAvailable: true, previewUrl: "/v1/hook-bridge/canvas/nodes/op/preview?v=7" };
  assert.equal(otterCanvasPreviewPath(ready), ready.previewUrl);
  assert.equal(otterCanvasPreviewPath({ ...ready, status: "error" }), null);
  assert.equal(otterCanvasPreviewPath({ ...ready, kind: "screenshot", status: "error" }), ready.previewUrl);
  assert.equal(otterCanvasPreviewPath({ ...ready, previewAvailable: false }), null);
});

test("ready nodes still use preview unavailable when no preview can be rendered", (context) => {
  context.after(() => {
    setLanguage("en");
  });

  const failedPreviewNode = {
    ...snapshot.nodes[0],
    id: "ready-art",
    kind: "art" as const,
    artId: "cloud-upscale",
    status: "ready" as const,
    previewAvailable: true,
    previewUrl: "/v1/hook-bridge/canvas/nodes/ready-art/preview",
  };
  const presentation = getOtterCanvasNodePresentation(
    failedPreviewNode,
    { hasResolvedPreview: false, previewFailed: true },
  );

  assert.deepEqual(presentation, {
    showPreviewImage: false,
    placeholderText: "Preview unavailable",
    detailText: null,
    placeholderTone: "neutral",
  });

  setLanguage("zh-Hans");
  const localizedPresentation = getOtterCanvasNodePresentation(
    failedPreviewNode,
    { hasResolvedPreview: false, previewFailed: true },
  );
  assert.equal(localizedPresentation.placeholderText, uiTextFor("zh-Hans", "otter.node.previewUnavailable"));
});

test("resolves edge endpoints from fitted node centers", () => {
  const target = {
    ...snapshot.nodes[0],
    id: "art",
    x: 700,
    width: 100,
    minified: true,
  };
  const graph = {
    ...snapshot,
    bounds: { x: 100, y: 200, width: 700, height: 250 },
    nodes: [snapshot.nodes[0], target],
    edges: [{
      id: "edge",
      sourceNodeId: "capture",
      sourcePortId: null,
      targetNodeId: "art",
      targetPortId: null,
    }],
  };
  const layout = fitOtterCanvas(graph, {
    width: 1000,
    height: 620,
    padding: 32,
    minimumNodeSize: 24,
  });
  const endpoints = edgeEndpoints(layout, graph.edges[0]);
  const [sourceNode, targetNode] = layout.nodes;
  assert.deepEqual(endpoints, {
    source: { x: sourceNode.x + sourceNode.width + 6, y: sourceNode.y + sourceNode.height / 2 },
    target: { x: targetNode.x - 4, y: targetNode.y + targetNode.height / 2 },
  });
});

test("projects daemon-supplied world edge points through the current layout", () => {
  const graph: OtterCanvasSnapshot = {
    ...snapshot,
    bounds: { x: 100, y: 200, width: 700, height: 250 },
    nodes: [
      { ...snapshot.nodes[0], id: "capture", x: 100, y: 200, width: 500, height: 250 },
      { ...snapshot.nodes[0], id: "art", kind: "art", artId: "resize", x: 700, y: 200, width: 100, height: 250 },
    ],
    edges: [{
      id: "edge",
      sourceNodeId: "capture",
      sourcePortId: null,
      sourcePoint: { x: 606, y: 325 },
      targetNodeId: "art",
      targetPortId: null,
      targetPoint: { x: 694, y: 325 },
    }],
  };
  const layout = fitOtterCanvas(graph, {
    width: 1000,
    height: 620,
    padding: 32,
    minimumNodeSize: 24,
  });
  const endpoints = edgeEndpoints(layout, graph.edges[0]);
  assert.deepEqual(endpoints, {
    source: { x: 708.5942857142858, y: 310 },
    target: { x: 826.2628571428571, y: 310 },
  });
});

test("missing edge nodes and stale selections degrade to null", () => {
  const layout = fitOtterCanvas(snapshot, {
    width: 1000,
    height: 620,
    padding: 32,
    minimumNodeSize: 24,
  });
  assert.equal(
    edgeEndpoints(layout, {
      id: "missing",
      sourceNodeId: "capture",
      sourcePortId: null,
      targetNodeId: "missing",
      targetPortId: null,
    }),
    null,
  );
  assert.equal(retainOtterCanvasSelection("missing", snapshot), null);
  assert.equal(retainOtterCanvasSelection("capture", snapshot), "capture");
});

test("empty and degenerate bounds never produce NaN", () => {
  const empty = fitOtterCanvas(
    { ...snapshot, bounds: { x: 0, y: 0, width: 0, height: 0 }, nodes: [] },
    { width: 1000, height: 620, padding: 32, minimumNodeSize: 24 },
  );
  assert.deepEqual(empty.nodes, []);
  assert.equal(Number.isFinite(empty.scale), true);
});

test("projects directional port badges and anchors Bezier link wires to port tips", () => {
  const graph: OtterCanvasSnapshot = {
    ...snapshot,
    bounds: { x: 100, y: 100, width: 1000, height: 420 },
    nodes: [
      {
        ...snapshot.nodes[0],
        id: "left-pin",
        x: 100,
        y: 100,
        width: 400,
        height: 360,
        inputPorts: [{ id: "image", label: "image", point: { x: 94, y: 136 }, connected: false }],
        outputPorts: [{ id: "output", label: "output", point: { x: 506, y: 136 }, connected: true }],
      },
      {
        ...snapshot.nodes[0],
        id: "right-art",
        kind: "art",
        artId: "neuro.official/stylize",
        x: 700,
        y: 100,
        width: 400,
        height: 360,
        inputPorts: [
          { id: "image", label: "image", point: { x: 694, y: 136 }, connected: true },
          { id: "prompt", label: "prompt", point: { x: 694, y: 172 }, connected: false },
        ],
        outputPorts: [{ id: "output", label: "output", point: { x: 1106, y: 136 }, connected: false }],
      },
    ],
    edges: [{
      id: "edge-1",
      sourceNodeId: "left-pin",
      sourcePortId: "output",
      sourcePoint: { x: 506, y: 136 },
      targetNodeId: "right-art",
      targetPortId: "image",
      targetPoint: { x: 694, y: 136 },
    }],
  };

  const layout = fitOtterCanvas(graph, {
    width: 1200,
    height: 700,
    padding: 40,
    minimumNodeSize: 24,
  });

  const unselected = projectCanvasPortOverlays(layout, graph.edges, new Set(), false);
  assert.equal(unselected.ports.length, 5);
  assert.equal(unselected.wires.length, 1);

  const srcOut = unselected.ports.find((p) => p.key === "left-pin:output:output");
  const dstIn = unselected.ports.find((p) => p.key === "right-art:input:image");
  const dstPrompt = unselected.ports.find((p) => p.key === "right-art:input:prompt");
  assert.ok(srcOut && dstIn && dstPrompt);
  assert.equal(srcOut.state, "connected");
  assert.equal(dstIn.state, "connected");
  assert.equal(dstPrompt.state, "idle");
  assert.equal(dstPrompt.showLabel, true);
  assert.deepEqual(unselected.wires[0].source, srcOut.wireTip);
  assert.deepEqual(unselected.wires[0].target, dstIn.wireTip);
  assert.equal(unselected.wires[0].active, false);

  const selected = projectCanvasPortOverlays(
    layout,
    graph.edges,
    new Set(["left-pin", "right-art"]),
    true,
  );
  assert.equal(selected.wires[0].active, true);
  assert.equal(
    selected.ports.find((p) => p.key === "left-pin:output:output")?.state,
    "active",
  );
});
