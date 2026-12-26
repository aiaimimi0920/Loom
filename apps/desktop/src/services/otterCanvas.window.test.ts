import assert from "node:assert/strict";
import test from "node:test";
import { includesNode, includesPort, includesWire, sceneWindow } from "./otterCanvas/sceneWindow.ts";
import { ioNode, pipeline } from "./otterCanvas.test-fixtures.ts";
import { projectCanvasPortOverlays, viewportLayout } from "./otterCanvas.ts";

test("fractional camera windows reuse small pans, not jumps, resizes or invalid cameras", () => {
  const initial = sceneWindow(null, -120.3, 3.52, 800, 600)!;
  assert.equal(sceneWindow(initial, -72.3, 3.52, 800, 600), initial);
  const moved = sceneWindow(initial, 100, 3.52, 800, 600)!;
  assert.notEqual(moved, initial);
  assert.equal(sceneWindow(moved, 52, 3.52, 800, 600), moved);
  assert.notEqual(sceneWindow(moved, 100, 3.52, 790, 600), moved);
  assert.equal(sceneWindow(moved, NaN, 0, 800, 600), null);
  assert.equal(sceneWindow(moved, 0, 0, 800, 0), null);
  assert.ok(includesNode(moved, { ...ioNode("wide"), x: -2000, width: 2200 }));
  assert.ok(!includesNode(moved, { ...ioNode("above"), y: -1800 }));
});

test("detail zoom trims SVG overscan but keeps a first pan and restores sustained pan reuse", () => {
  const at = (previous: ReturnType<typeof sceneWindow>, x: number, scale?: number) =>
    sceneWindow(previous, x, 0, 800, 520, scale)!;
  const wide = at(null, 0);
  const tight = at(wide, 0, 1);
  assert.ok(tight.left > wide.left && tight.bottom < wide.bottom);
  assert.equal(at(tight, 48, 1), tight);
  assert.ok(tight.right >= 800 + 48 + 64 && tight.left <= -48 - 64);
  const moved = at(tight, 96, 1);
  assert.notEqual(moved, tight);
  assert.ok(moved.left - 96 < tight.left);
  assert.equal(at(moved, 0, 1), moved);
  assert.equal(at(moved, 192, 1), moved);
  const zoomed = at(moved, 96, 1.15);
  assert.equal(zoomed.left - 96, tight.left);
  assert.equal(at(zoomed, 96).left - 96, wide.left);
  assert.equal(at(zoomed, 96, .49).left - 96, tight.left);
  for (const scale of [NaN, Infinity, 0, -1]) assert.equal(at(wide, 96, scale), wide);
});

test("sparse detail keeps the same world region across the overview scale cutoff", () => {
  const at = (previous: ReturnType<typeof sceneWindow>, scale?: number, dx = 0) =>
    sceneWindow(previous, -400 + dx, -260, 800, 520, scale)!;
  const wide = at(null), low = at(null, .48), high = at(low, .48 * 1.15);
  assert.ok(low.left > wide.left && high.left >= wide.left);
  assert.equal(high.left, low.left * 1.15);
  assert.equal(high.bottom, low.bottom * 1.15);
  assert.equal(at(high, .48 * 1.15, 48), high);
  assert.equal(at(wide, undefined, 96), wide);
  assert.deepEqual(at(high, .48), low);
});

test("nearby zoom reuses world bounds only with sufficient and bounded bleed on every side", () => {
  const initial = sceneWindow(null, -400, -260, 800, 520, 1)!;
  const next = sceneWindow(initial, -400, -260, 800, 520, 1.15)!;
  assert.equal(next.left, initial.left * 1.15);
  assert.equal(next.bottom, initial.bottom * 1.15);
  assert.equal(sceneWindow(next, -400, -260, 800, 520, 1.15), next);
  for (const [x, y, scale] of [[-400, -260, 2], [-400, -260, .8], [-500, -260, 1.15], [-400, -150, 1.15]]) {
    assert.deepEqual(sceneWindow(initial, x, y, 800, 520, scale), sceneWindow(null, x, y, 800, 520, scale));
  }
});

test("cubic control hull retains crossing, reverse and self-loop paths, not unrelated rows", () => {
  const box = sceneWindow(null, 0, 0, 800, 600)!;
  const wire = (x1: number, x2: number, y1 = 50, y2 = 50) => includesWire(box, {
    id: "wire", active: false, source: { x: x1, y: y1 }, target: { x: x2, y: y2 },
  });
  assert.ok(wire(-2000, 2400));
  assert.ok(wire(2400, -2000));
  assert.ok(wire(box.left - 5, box.left - 5));
  assert.ok(wire(box.right + 550, box.right + 100));
  assert.ok(!wire(box.right + 550, box.right + 200));
  assert.ok(!wire(-2000, 2400, box.top - 3, box.top - 1));
  assert.ok(wire(300, 300, -2000, 2400));
});

test("unbounded labels facing into the scene survive even when their sockets are outside", () => {
  const layout = viewportLayout(pipeline, { scale: 1, offsetX: 0, offsetY: 0 });
  const { ports } = projectCanvasPortOverlays(layout, pipeline.edges, new Set(), false);
  const box = sceneWindow(null, 0, 0, 800, 600)!;
  const left = { ...ports[0], socketCx: -800, showLabel: true };
  const right = { ...left, socketCx: 1600 };
  assert.ok(includesPort(box, { ...left, side: "output" }));
  assert.ok(includesPort(box, { ...right, side: "input" }));
  assert.ok(!includesPort(box, { ...left, side: "input" }));
  assert.ok(!includesPort(box, { ...right, side: "output" }));
  assert.ok(!includesPort(box, { ...left, side: "output", showLabel: false }));
  assert.ok(!includesPort(box, { ...left, side: "output", socketCy: -2000 }));
});
