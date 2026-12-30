import assert from "node:assert/strict";
import test from "node:test";
import { batchPaths, columnText, svgCoordinate } from "../components/otter/otterCanvasPathData.ts";
import {
  sameHighlight,
  sameMinimapGraph,
  sameNodeDisplay,
  sameOverlay,
} from "../components/otter/otterCanvasRendering.ts";
import { viewportLayout, type OtterCanvasNode, type OtterCanvasSnapshot } from "./otterCanvas.ts";
import { pipeline } from "./otterCanvas.test-fixtures.ts";

test("overview coordinates preserve the same SVG text before and after cache saturation", () => {
  const values = [-0, -0.00004, -0.00005, -0.000051, 0.00005, 3.00123, 3.00124, 3.00126,
    -999999999.99994, 1e9, -1e9 - 0.000013, Number.MAX_VALUE];
  const cache = new Map<number, string>();
  for (const value of [...values, ...Array.from({ length: 1024 }, (_, i) => i / 7), ...values]) {
    const expected = String(Math.abs(value) < 1e9 ? Math.round(value * 1e4) / 1e4 : value);
    assert.equal(String(svgCoordinate(value)), expected);
    assert.equal(columnText(value, cache), expected);
  }
  assert.equal(cache.size, 256);
});

test("overview path text matches native rounding for every four-digit fraction and sign", () => {
  for (let i = 0; i < 10000; i++) {
    const fraction = i / 1e4;
    for (const value of [fraction, -fraction, 1024 + fraction, -1024 - fraction, (i + .5) / 1e4, -(i + .5) / 1e4]) {
      assert.equal(svgCoordinate(value), String(Math.round(value * 1e4) / 1e4));
    }
  }
  for (const value of [99999.99995, -100000.00005, 214748.36485, -214748.36485, 1e9 - .00001, -1e9, 1e21]) {
    assert.equal(svgCoordinate(value), String(Math.abs(value) < 1e9 ? Math.round(value * 1e4) / 1e4 : value));
  }
});

test("wire batches share rounded endpoints and skip arrow serialization for source-only moves", () => {
  const wire = { id: "one", source: { x: -1.123456, y: 8 }, target: { x: 10, y: -2.123456 }, active: false };
  const wires = [wire, { ...wire, id: "two", target: { x: 12, y: 8 } }];
  const span = { start: 0, end: 2 };
  const { curves, arrows } = batchPaths(wires, span, 2.35);
  assert.equal(curves, "M-1.1235 8C34.8765 8 -26 -2.1235 10 -2.1235M-1.1235 8C34.8765 8 -24 8 12 8");
  assert.equal(arrows, "M12.82 -2.1235l-21.15 -7.285v14.57ZM14.82 8l-21.15 -7.285v14.57Z");
  assert.deepEqual(batchPaths(wires, span, null), { curves, arrows: "" });
});

test("a shared target row never overrides a distinct source or the next target", () => {
  const wires = [3.0012, 3.0012, 3.0013, -3.0012].map((y, i) => ({
    id: String(i), source: { x: i, y: i === 0 ? y : i + .0025 }, target: { x: i + 10, y }, active: true,
  }));
  const separate = wires.map((_, i) => batchPaths(wires, { start: i, end: i + 1 }, 3.1));
  assert.deepEqual(batchPaths(wires, { start: 0, end: wires.length }, 3.1), {
    curves: separate.map(p => p.curves).join(""), arrows: separate.map(p => p.arrows).join(""),
  });
});

function overlay(graph: OtterCanvasSnapshot) {
  return {
    layout: viewportLayout(graph, { offsetX: 0, offsetY: 0, scale: 1 }),
    edges: graph.edges,
    selectedNodeId: "a",
    highlighted: new Set(["a", "b", "c"]),
  };
}

test("a fresh payload can reuse wires and minimap but not changed node presentation", () => {
  const before = overlay(pipeline);
  const next = structuredClone(pipeline);
  next.revision = "updated";
  next.nodes[1].params = { strength: 2 };
  assert.ok(sameNodeDisplay(pipeline.nodes[1], next.nodes[1]));
  const changes: Partial<OtterCanvasNode>[] = [
    { label: "renamed" }, { previewAvailable: true }, { previewUrl: "/preview?v=2" },
    { opacity: 0.4 }, { status: "error" }, { errorMessage: "new details" },
  ];
  for (const change of changes) {
    next.nodes[1] = { ...pipeline.nodes[1], ...change };
    assert.equal(sameNodeDisplay(pipeline.nodes[1], next.nodes[1]), false, JSON.stringify(change));
    assert.ok(sameOverlay(before, overlay(next)));
    assert.ok(sameMinimapGraph(pipeline, next));
  }
});

test("node drawing tracks crop offsets and ratios, not the crop object identity", () => {
  const crop = { imageWidthRatio: 2, imageHeightRatio: 2, offsetXRatio: 0, offsetYRatio: 1 };
  const node = { ...pipeline.nodes[0], minified: true, crop };
  assert.ok(sameNodeDisplay(node, structuredClone(node)));
  for (const key of Object.keys(crop)) {
    assert.equal(sameNodeDisplay(node, { ...node, crop: { ...crop, [key]: 3 } }), false, key);
  }
});

test("geometry, ordering and edge routing invalidate both projections even at the same revision", () => {
  const changes: ((s: OtterCanvasSnapshot) => void)[] = [
    s => s.nodes.reverse(), s => s.nodes.pop(), s => s.edges.reverse(), s => s.edges.pop(),
    s => s.nodes[1].x++, s => s.nodes[1].y++, s => s.nodes[1].width++, s => s.nodes[1].height++,
    s => s.nodes[1].minified = true, s => s.edges[0].sourceNodeId = "lonely",
    s => s.edges[0].targetNodeId = "lonely", s => s.edges[0].sourcePortId = "port",
    s => s.edges[0].targetPortId = "port", s => s.edges[0].id = "changed",
    s => s.edges[0].sourcePoint = { x: 7, y: 2 }, s => s.edges[0].targetPoint = { x: 8, y: 3 },
  ];
  for (const change of changes) {
    const next = structuredClone(pipeline);
    change(next);
    assert.equal(sameOverlay(overlay(pipeline), overlay(next)), false, String(change));
    assert.equal(sameMinimapGraph(pipeline, next), false, String(change));
  }
});

test("port inference, explicit arrays, anchors and transforms participate in overlay equality", () => {
  const port = { id: "in", label: "Image", connected: true, point: { x: 1, y: 10 } };
  const start = overlay(pipeline);
  const explicit = structuredClone(start);
  explicit.layout.nodes[1].inputPorts = [port];
  assert.ok(sameOverlay(explicit, structuredClone(explicit)));
  for (const changed of [{ ...port, id: "other" }, { ...port, label: "new" },
    { ...port, connected: false }, { ...port, point: { x: 1, y: 11 } }]) {
    const next = structuredClone(explicit);
    next.layout.nodes[1].inputPorts = [changed];
    assert.equal(sameOverlay(explicit, next), false);
  }
  for (const change of [{ inputPorts: [] }, { outputPorts: [] }, { kind: "unknown" as const },
    { params: { image: "__DISABLED__" } }]) {
    const next = structuredClone(start);
    Object.assign(next.layout.nodes[0], change);
    assert.equal(sameOverlay(start, next), false);
  }
  for (const key of ["scale", "worldOriginX", "worldOriginY", "screenOriginX", "screenOriginY"] as const) {
    const next = structuredClone(start);
    next.layout[key]++;
    assert.equal(sameOverlay(start, next), false, key);
  }
});

test("equivalent connected selections share drawing only while membership and active state agree", () => {
  const before = overlay(pipeline);
  assert.ok(sameHighlight(before, { selectedNodeId: "b", highlighted: new Set(["b", "c", "a"]) }));
  assert.equal(sameHighlight(before, { ...before, selectedNodeId: null }), false);
  assert.equal(sameHighlight(before, { ...before, highlighted: new Set(["a", "b", "lonely"]) }), false);
  assert.equal(sameHighlight(before, { ...before, highlighted: new Set(["a"]) }), false);
});
