import assert from "node:assert/strict";
import test from "node:test";
import { projectCanvasPortOverlays, viewportLayout } from "./otterCanvas.ts";
import { wirePath } from "./otterCanvas/edgeGeometry.ts";
import type { OverlayInput } from "./otterCanvas/overlayInputs.ts";
import { projectedPort, projectOverlayFrame } from "./otterCanvas/ports.ts";
import { ioSnapshot } from "./otterCanvas.test-fixtures.ts";

function chain(size: number): OverlayInput {
  const ids = Array.from({ length: size }, (_, i) => `n${i}`);
  const graph = ioSnapshot(ids, ids.slice(1).map((id, i) => [ids[i], id]));
  graph.nodes.forEach((node, i) => { node.x = i * 120; });
  return {
    layout: viewportLayout(graph, { scale: 1, offsetX: 0, offsetY: 0 }),
    edges: graph.edges,
    highlighted: new Set(),
    selectedNodeId: null,
  };
}

type Frame = ReturnType<typeof projectOverlayFrame>;

function advance(previous: Frame, change: (next: OverlayInput) => void) {
  const next = structuredClone(previous.input);
  change(next);
  const frame = projectOverlayFrame(next, previous);
  const full = projectCanvasPortOverlays(next.layout, next.edges, next.highlighted, next.selectedNodeId !== null);
  assert.deepEqual(frame.ports.map(projectedPort), full.ports);
  assert.deepEqual(frame.wires.map(wire => ({ ...wire, d: wirePath(wire) })), full.wires);
  return frame;
}

test("frames defer SVG paths but public wires retain absolute cubic handles in both directions", () => {
  const frame = projectOverlayFrame(chain(256));
  assert.ok(frame.wires.every(wire => !("d" in wire)));
  const { layout, edges, highlighted } = frame.input;
  const full = projectCanvasPortOverlays(layout, edges, highlighted, false);
  assert.equal(full.wires[0].d, "M 94 40 C 130 40, 70 40, 106 40");
  const wire = frame.wires[0];
  assert.equal(wirePath({ ...wire, target: { x: -906, y: 24 } }), "M 94 40 C 274 40, -1086 24, -906 24");
  assert.equal(wirePath({ ...wire, target: { x: 194, y: 80 } }), "M 94 40 C 142 40, 146 80, 194 80");
  assert.equal(wirePath({ ...wire, target: wire.source }), "M 94 40 C 130 40, 58 40, 94 40");
});

test("translated badges share only their local geometry and keep the screen-space projection absolute", () => {
  const before = projectOverlayFrame(chain(2));
  const moved = advance(before, next => { next.layout.nodes[0].x += 10; });
  const [input, output] = moved.ports;
  assert.equal(input.shape, before.ports[2].shape);
  assert.equal(output.shape, before.ports[1].shape);
  assert.notEqual(input.shape, output.shape);
  assert.ok(input.shape.pathD.includes(" L -14 0 L "));
  const absolute = projectedPort(output);
  assert.equal(absolute.pathD, "M 90 31 L 97.84 31 L 104 40 L 97.84 49 L 90 49 Z");
  assert.ok(!("shape" in absolute) && !("badgeX" in absolute));
  assert.equal(absolute.wireTip, moved.wires[0].source);
  const resized = advance(moved, next => { next.layout.nodes[0].height = 20; });
  assert.notEqual(resized.ports[0].shape, input.shape);
  assert.equal(resized.ports[0].shape.height, 9);
});

test("moving one middle node keeps every unrelated badge and wire by reference", () => {
  const before = projectOverlayFrame(chain(256));
  const saved = structuredClone(before);
  const after = advance(before, next => { next.layout.nodes[127].x += 40; });
  assert.equal(after.plan, before.plan);
  assert.equal(after.ports.length, 512);
  assert.equal(after.wires.length, 255);
  after.ports.forEach((port, i) => assert.equal(port === before.ports[i], port.nodeId !== "n127"));
  after.wires.forEach((wire, i) => assert.equal(wire === before.wires[i], i !== 126 && i !== 127));
  assert.deepEqual(before, saved, "new projection mutated the committed frame");
  const fork = advance(before, next => { next.layout.nodes[0].y += 30; });
  assert.equal(fork.wires[126], before.wires[126]);
});

test("explicit anchors, fan-out, self-links and unnamed slot zero follow their bound tips", () => {
  const graph = chain(4);
  const first = graph.layout.nodes[0];
  first.inputPorts = [{ id: "image", label: "in", connected: true, point: { x: 0, y: 16 } }];
  first.outputPorts = ["output_image", "mask"].map((id, i) => ({
    id, label: id, connected: true, point: { x: 80, y: 20 + 40 * i },
  }));
  graph.edges.push(
    { ...graph.edges[0], id: "fan", targetNodeId: "n2", sourcePortId: null },
    { ...graph.edges[0], id: "self", targetNodeId: "n0", sourcePortId: "mask" },
  );
  const before = projectOverlayFrame(graph);
  const after = advance(before, next => { next.layout.nodes[0].outputPorts![0].point.y += 15; });
  assert.equal(after.plan, before.plan);
  assert.notEqual(after.wires[0], before.wires[0]);
  assert.equal(after.wires[0].source, after.ports[1].wireTip);
  assert.equal(after.wires[3].source, after.ports[1].wireTip);
  assert.equal(after.wires[4], before.wires[4]);
  assert.equal(after.wires[4].target, after.ports[0].wireTip);
  const resized = advance(after, next => { next.layout.nodes[0].height = 40; });
  assert.equal(resized.ports[2].showLabel, false);
  assert.equal(resized.wires[4].source.y, 30);
  const zoomed = advance(resized, next => { next.layout.scale = 0.5; next.layout.worldOriginY = 12; });
  assert.equal(zoomed.plan, resized.plan);
  assert.notEqual(zoomed.ports[3], resized.ports[3]);
});

test("mixed fallback edges, disappearing point pairs and duplicate node ids do not shift wire indices", () => {
  const graph = chain(4);
  graph.layout.nodes[0].outputPorts = [];
  graph.layout.nodes.push({ ...graph.layout.nodes[0], x: 900 });
  graph.edges.unshift({ ...graph.edges[0], id: "dangling", targetNodeId: "missing" });
  const before = projectOverlayFrame(graph);
  assert.equal(before.wires.length, 3);
  const shown = advance(before, next => {
    next.edges[0].sourcePoint = { x: 10, y: 20 };
    next.edges[0].targetPoint = { x: 30, y: 40 };
    next.layout.nodes[0].minified = true;
  });
  assert.equal(shown.wires.length, 4);
  assert.equal(shown.wires[1].source.x, 84);
  const moved = advance(shown, next => { next.edges[0].targetPoint!.x++; });
  assert.equal(moved.wires[0].target.x, 31);
  assert.equal(moved.wires[1], shown.wires[1]);
  const hidden = advance(moved, next => { next.edges[0].targetPoint = null; });
  assert.equal(hidden.wires[0].id, graph.edges[1].id);
  advance(hidden, next => { next.layout.nodes[0].x++; });
});

test("selection colors connected ports on either endpoint but only wires inside the selection", () => {
  const graph = chain(4);
  graph.layout.nodes[1].outputPorts = ["output_image", "extra", "idle"].map(id => ({
    id, label: id, connected: id === "extra", point: { x: 200, y: 20 },
  }));
  graph.edges[0].targetPortId = null;
  graph.edges.push({ ...graph.edges[1], id: "self", targetNodeId: "n1" });
  const before = projectOverlayFrame(graph);
  const selected = advance(before, next => {
    next.selectedNodeId = "n1";
    next.highlighted = new Set(["n1", "n2"]);
  });
  assert.deepEqual(selected.ports.map(p => p.state), ["idle", "connected", "active", "active", "active",
    "idle", "active", "active", "connected", "idle"]);
  assert.deepEqual(selected.wires.map(w => w.active), [false, true, false, true]);
  const moved = advance(selected, next => {
    next.layout.nodes[1].x += 10;
    next.highlighted = new Set(["n0", "n1"]);
  });
  assert.deepEqual(moved.wires.map(w => w.active), [true, false, false, true]);
  assert.equal(moved.wires[0].target, moved.ports[2].wireTip);
  assert.notEqual(moved.wires[0].target.x, selected.wires[0].target.x);
  const cleared = advance(moved, next => { next.selectedNodeId = null; });
  assert.deepEqual(cleared.ports.map(p => p.state), before.ports.map(p => p.state));
  assert.ok(cleared.wires.every(w => !w.active));
});

test("component switches share topology, unchanged objects and every bound tip without mutating earlier frames", () => {
  const graph = chain(256);
  const before = projectOverlayFrame({ ...graph, selectedNodeId: "n1", highlighted: new Set(["n1", "n2"]) });
  const saved = structuredClone(before);
  const switched = advance(before, next => {
    next.selectedNodeId = "n2";
    next.highlighted = new Set(["n2", "n3"]);
  });
  assert.equal(switched.plan, before.plan);
  assert.notEqual(switched.highlight, before.highlight);
  switched.ports.forEach((port, i) => {
    assert.equal(port === before.ports[i], port.nodeId !== "n1" && port.nodeId !== "n3");
    assert.equal(port.wireTip, before.ports[i].wireTip);
  });
  switched.wires.forEach((wire, i) => assert.equal(wire === before.wires[i], i !== 1 && i !== 2));
  const zoomed = advance(switched, next => { next.layout.scale = .5; });
  assert.equal(zoomed.highlight, switched.highlight);
  const rerouted = advance(zoomed, next => { next.edges[2].targetNodeId = "n4"; });
  assert.notEqual(rerouted.plan, zoomed.plan);
  assert.equal(rerouted.wires[2].active, false);
  const cleared = advance(before, next => { next.selectedNodeId = null; });
  assert.equal(cleared.plan, before.plan);
  assert.equal(cleared.highlight, null);
  assert.deepEqual(before, saved);
});

test("port definitions, inferred inputs, routing and order invalidate bindings", () => {
  const before = projectOverlayFrame(chain(5));
  const changes: ((next: OverlayInput) => void)[] = [
    next => { next.layout.nodes[0].params = { image: "__DISABLED__" }; },
    next => { next.layout.nodes[0].kind = "unknown"; },
    next => { next.layout.nodes[0].outputPorts = []; },
    next => { next.edges[0].sourcePortId = "changed"; },
    next => { next.edges[0].targetNodeId = "n4"; },
    next => next.edges.reverse(), next => next.layout.nodes.reverse(),
    next => next.edges.pop(), next => next.layout.nodes.pop(),
  ];
  for (const change of changes) {
    assert.notEqual(advance(before, change).plan, before.plan, String(change));
  }
});
