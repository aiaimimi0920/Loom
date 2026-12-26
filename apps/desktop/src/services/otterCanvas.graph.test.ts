import assert from "node:assert/strict";
import test from "node:test";
import { parseWorkflowYamlLite } from "./workflowStudio.ts";

import {
  buildSubWorkflowYaml,
  connectedNodeIds,
  edgeWorldEndpoints,
  isEdgeHighlighted,
  projectCanvasPortOverlays,
  viewportLayout,
  type OtterCanvasSnapshot,
} from "./otterCanvas.ts";
import { ioSnapshot, pipeline } from "./otterCanvas.test-fixtures.ts";

test("connectedNodeIds returns the whole component reachable in either direction", () => {
  assert.deepEqual([...connectedNodeIds(pipeline, "b")].sort(), ["a", "b", "c"]);
  assert.deepEqual([...connectedNodeIds(pipeline, "c")].sort(), ["a", "b", "c"]);
});

test("connectedNodeIds prefers daemon component ids when present", () => {
  const withComponents: OtterCanvasSnapshot = {
    ...pipeline,
    nodes: [
      { ...pipeline.nodes[0], componentId: "group-1" },
      { ...pipeline.nodes[1], componentId: "group-1" },
      { ...pipeline.nodes[2], componentId: "group-1" },
      { ...pipeline.nodes[3], componentId: "group-2" },
    ],
    edges: [],
  };
  assert.deepEqual([...connectedNodeIds(withComponents, "b")].sort(), ["a", "b", "c"]);
  assert.deepEqual([...connectedNodeIds(withComponents, "lonely")], ["lonely"]);
});

test("edgeWorldEndpoints consumes daemon geometry when present", () => {
  const edge = {
    id: "edge-1",
    sourceNodeId: "a",
    sourcePortId: null,
    sourcePoint: { x: 86, y: 40 },
    targetNodeId: "b",
    targetPortId: null,
    targetPoint: { x: 194, y: 40 },
  };
  assert.deepEqual(edgeWorldEndpoints(pipeline, edge), {
    source: { x: 86, y: 40 },
    target: { x: 194, y: 40 },
  });
});

test("inferred ports retain first-seen order, disabled inputs and untyped edge state", () => {
  const layout = viewportLayout(pipeline, { scale: 1, offsetX: 0, offsetY: 0 });
  layout.nodes[1].params = { image: "__DISABLED__" };
  layout.nodes[2].kind = "unknown";
  layout.nodes[3].params = { image: "__DISABLED__" };
  const edges = [" mask ", "image", "mask", null].map((targetPortId, i) => ({
    ...pipeline.edges[0], id: `multi-${i}`, targetPortId, sourcePortId: i === 1 ? "other" : "out",
  }));
  const { ports, wires } = projectCanvasPortOverlays(layout, [...edges, pipeline.edges[1]], new Set(["a"]), true);
  assert.deepEqual(ports.map(p => `${p.key}:${p.state}`), [
    "a:input:image:idle", "a:output:out:active", "a:output:other:active",
    "b:input:image:connected", "b:input:mask:connected", "b:output:output:connected",
    "c:input:input:connected", "lonely:output:output:idle",
  ]);
  assert.equal(wires.length, 5);
  assert.equal(wires[2].target, ports[4].wireTip);
  assert.equal(wires[3].target, ports[3].wireTip);
  assert.equal(wires[0].active, false);
});

test("empty port lists use first matching node geometry, complete point pairs and mixed tips", () => {
  const layout = viewportLayout(pipeline, { scale: 2, offsetX: 10, offsetY: 15 });
  layout.nodes[0].outputPorts = [];
  layout.nodes[1].inputPorts = [];
  layout.nodes[1].minified = true;
  layout.nodes.push({ ...layout.nodes[0], x: 900 });
  const edges = [
    { ...pipeline.edges[0], sourcePoint: { x: 99, y: 99 } },
    { ...pipeline.edges[0], id: "missing", targetNodeId: "gone" },
    { ...pipeline.edges[0], id: "points", targetNodeId: "gone", sourcePoint: { x: 20, y: 25 }, targetPoint: { x: 30, y: 35 } },
    { ...pipeline.edges[0], id: "mixed", targetNodeId: "c" },
  ];
  const { ports, wires } = projectCanvasPortOverlays(layout, edges, new Set(), false);
  assert.deepEqual(wires.map(w => w.id), ["e1", "points", "mixed"]);
  assert.deepEqual(wires[0].source, { x: 146, y: 50 });
  assert.deepEqual(wires[0].target, { x: 376, y: 50 });
  assert.deepEqual(wires[1].source, { x: 20, y: 20 });
  assert.deepEqual(wires[1].target, { x: 40, y: 40 });
  assert.deepEqual(wires[2].source, wires[0].source);
  assert.equal(wires[2].target, ports.find(p => p.key === "c:input:image")!.wireTip);
});

test("connectedNodeIds isolates a node with no edges", () => {
  assert.deepEqual([...connectedNodeIds(pipeline, "lonely")], ["lonely"]);
});

test("overlay fallback reads node and edge ids a bounded number of times per item", () => {
  const ids = Array.from({ length: 256 }, (_, i) => `node-${i}`);
  const graph = ioSnapshot(ids, ids.slice(1).map((id, i) => [ids[i], id]));
  const layout = viewportLayout(graph, { scale: 1, offsetX: 0, offsetY: 0 });
  let nodeReads = 0;
  let edgeReads = 0;
  // One inferred side triggers port discovery; the other has no tips and needs node geometry.
  layout.nodes = layout.nodes.map(node => ({
    ...node, inputPorts: [], get id() { nodeReads++; return node.id; },
  }));
  const edges = graph.edges.map(edge => ({
    ...edge, get sourceNodeId() { edgeReads++; return edge.sourceNodeId; },
  }));
  const { wires } = projectCanvasPortOverlays(layout, edges, new Set(), false);
  assert.equal(wires.length, edges.length);
  assert.ok(nodeReads < ids.length * 24, `excessive node scans: ${nodeReads}`);
  assert.ok(edgeReads < edges.length * 12, `excessive edge scans: ${edgeReads}`);
});

test("connectedNodeIds returns empty for null or unknown node", () => {
  assert.equal(connectedNodeIds(pipeline, null).size, 0);
  assert.equal(connectedNodeIds(pipeline, "missing").size, 0);
});

test("isEdgeHighlighted requires both endpoints", () => {
  assert.equal(isEdgeHighlighted(pipeline.edges[0], connectedNodeIds(pipeline, "a")), true);
  assert.equal(isEdgeHighlighted(pipeline.edges[0], new Set(["a"])), false);
});

test("buildSubWorkflowYaml emits members with upstream needs and drops outside edges", () => {
  const graph: OtterCanvasSnapshot = {
    ...pipeline,
    edges: [...pipeline.edges, {
      id: "outside", sourceNodeId: "lonely", sourcePortId: "output_image",
      targetNodeId: "b", targetPortId: "outside_image",
    }],
  };
  const yaml = buildSubWorkflowYaml(graph, new Set(["a", "b"]), "my-pipe");
  const workflow = parseWorkflowYamlLite(yaml);
  assert.equal(workflow.name, "my-pipe");
  assert.deepEqual(workflow.nodes, [
    { id: "a", uses: "sticker", needs: [], with: {} },
    { id: "resize", uses: "resize", needs: ["a"], with: { image: "${{ nodes.a.outputs.output_image }}" } },
  ]);
});

test("buildSubWorkflowYaml prefers daemon workflow export metadata", () => {
  const daemonSnapshot: OtterCanvasSnapshot = {
    ...pipeline,
    nodes: [
      { ...pipeline.nodes[0], componentId: "pipe-1", workflowNodeId: "capture", upstreamWorkflowNodeIds: [] },
      { ...pipeline.nodes[1], componentId: "pipe-1", workflowNodeId: "resize", upstreamWorkflowNodeIds: ["capture"] },
      { ...pipeline.nodes[2], componentId: "pipe-1", workflowNodeId: "resize-2", upstreamWorkflowNodeIds: ["resize"] },
      { ...pipeline.nodes[3], componentId: "pipe-2", workflowNodeId: "lonely", upstreamWorkflowNodeIds: [] },
    ],
  };
  const yaml = buildSubWorkflowYaml(daemonSnapshot, connectedNodeIds(daemonSnapshot, "a"), "pipe");
  assert.match(yaml, /name: 'pipe'/);
  assert.match(yaml, /- id: capture/);
  assert.match(yaml, /uses: 'sticker'/);
  assert.ok(!yaml.includes("uses: 'screenshot'"));
  assert.match(yaml, /- id: resize/);
  assert.match(yaml, /- id: resize-2/);
  assert.match(yaml, /needs: \[capture\]/);
  assert.match(yaml, /needs: \[resize\]/);
  assert.ok(!yaml.includes("lonely"));
});

test("buildSubWorkflowYaml quotes YAML-sensitive names and tool ids", () => {
  const tricky: OtterCanvasSnapshot = {
    ...pipeline,
    nodes: [
      { ...pipeline.nodes[0], workflowNodeId: "capture", upstreamWorkflowNodeIds: [] },
      { ...pipeline.nodes[1], artId: "resize:smart's", workflowNodeId: "resize", upstreamWorkflowNodeIds: ["capture"] },
      { ...pipeline.nodes[2], workflowNodeId: "ocr", upstreamWorkflowNodeIds: ["resize"] },
      { ...pipeline.nodes[3], workflowNodeId: "lonely", upstreamWorkflowNodeIds: [] },
    ],
  };
  const yaml = buildSubWorkflowYaml(tricky, connectedNodeIds(tricky, "a"), "Otter: Export's");
  assert.match(yaml, /name: 'Otter: Export''s'/);
  assert.match(yaml, /uses: 'resize:smart''s'/);
});
