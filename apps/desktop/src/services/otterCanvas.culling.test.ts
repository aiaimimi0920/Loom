import assert from "node:assert/strict";
import test from "node:test";
import { canvasGrid } from "../../tests/canvas-grid.ts";
import { ioSnapshot } from "./otterCanvas.test-fixtures.ts";
import { viewportLayout } from "./otterCanvas/layout.ts";
import type { OverlayInput } from "./otterCanvas/overlayInputs.ts";
import { projectOverlayFrame } from "./otterCanvas/ports.ts";
import { includesPort, includesWire, sceneWindow, type SceneWindow } from "./otterCanvas/sceneWindow.ts";

type Frame = ReturnType<typeof projectOverlayFrame>;

// The unwindowed projection is the reference, including render order, explicit
// overrides, dangling edges, and port tips that never mount a badge themselves.
function compare(input: OverlayInput, clip: SceneWindow, prior?: Frame) {
  const full = projectOverlayFrame(input);
  const next = projectOverlayFrame(input, prior, clip);
  assert.equal(next.wireCount, full.wires.length);
  assert.deepEqual(next.ports.filter(p => includesPort(clip, p)), full.ports.filter(p => includesPort(clip, p)));
  assert.deepEqual(next.wires.filter(w => includesWire(clip, w)), full.wires.filter(w => includesWire(clip, w)));
  return next;
}

test("windowed projection bounds actual slot work and restores skipped tips on reverse pans", () => {
  const { scene: graph } = canvasGrid();
  const input = { layout: viewportLayout(graph, { scale: 2, offsetX: -200, offsetY: -130 }),
    edges: graph.edges, selectedNodeId: null, highlighted: new Set<string>() };
  const center = sceneWindow(null, 0, 0, 800, 520)!;
  const initial = compare(input, center);
  const saved = structuredClone(initial);
  assert.ok(initial.bySlot.filter(Boolean).length < 200);
  assert.ok(initial.wires.length < 60);
  assert.equal(initial.wires.at(-1)?.target, initial.bySlot[543 * 2]?.wireTip);
  const selected = compare({ ...input, selectedNodeId: "pin-512", highlighted: new Set(["pin-512", "pin-543"]) }, center, initial);
  assert.equal(selected.plan, initial.plan);
  assert.deepEqual(selected.wires.filter(w => w.active).map(w => w.id), [graph.edges.at(-1)!.id]);
  assert.equal(selected.bySlot[543 * 2]?.state, "active");
  assert.equal(selected.wires.at(-1)?.target, initial.wires.at(-1)?.target);
  const pan = compare(input, sceneWindow(null, 3400, -1900, 800, 520)!, selected);
  const back = compare(input, center, pan);
  assert.deepEqual(back.ports, initial.ports);
  assert.deepEqual(initial, saved);
  const all = projectOverlayFrame(input, back, null);
  assert.equal(all.ports.length, 2048);
  assert.equal(all.wires.length, 993);
  assert.deepEqual(all.ports, projectOverlayFrame(input).ports);
});

test("mixed labels, explicit anchors, tiny rails, fallback points and crossing wires match full projection", () => {
  let state = 731;
  const random = () => (state = (state * 16807) % 2147483647) / 2147483647;
  const ids = Array.from({ length: 120 }, (_, i) => `n${i}`);
  const graph = ioSnapshot(ids, ids.map((id, i) => [id, ids[(i * 17) % ids.length]]));
  graph.nodes.forEach((node, i) => {
    node.kind = "art";
    node.x = (random() - .5) * 6200;
    node.y = (random() - .5) * 3200;
    node.height = i % 7 ? 300 * random() + .1 : .25;
    node.minified = i % 5 === 0;
    if (i % 4 === 0) node.inputPorts = [];
    if (i % 3 === 0) node.outputPorts = ["output_image", "mask"].map(id => ({
      id, label: id, point: { x: 0, y: node.y + random() * 400 }, connected: true,
    }));
    if (i % 4 === 0) {
      graph.edges[i].sourcePoint = { x: 75, y: 145 };
      graph.edges[i].targetPoint = { x: -900, y: -450 };
    }
  });
  graph.edges.unshift({ ...graph.edges[1], id: "dangling", sourceNodeId: "missing" });
  const highlighted = new Set(ids.slice(0, 40));
  let frame: Frame | undefined;
  for (const scale of [.05, .49, .62, 1, 2.7, 6]) {
    const layout = viewportLayout(graph, { scale, offsetX: -201, offsetY: 115 });
    for (let i = 0; i < 8; i++) {
      const clip = sceneWindow(null, (random() - .5) * 3000, (random() - .5) * 1400, 800, 520)!;
      frame = compare({ layout, edges: graph.edges, selectedNodeId: ids[0], highlighted }, clip, frame);
    }
  }
});
