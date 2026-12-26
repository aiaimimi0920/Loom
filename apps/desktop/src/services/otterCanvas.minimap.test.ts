import assert from "node:assert/strict";
import test from "node:test";
import { edgeWorldEndpoints, isEdgeHighlighted, type OtterCanvasSnapshot } from "./otterCanvas.ts";
import { minimapFrame, type MinimapInput } from "./otterCanvas/minimapFrame.ts";
import { ioSnapshot } from "./otterCanvas.test-fixtures.ts";

function fixture(): MinimapInput {
  const ids = Array.from({ length: 100 }, (_, i) => `n-${i}`);
  const snapshot = ioSnapshot(ids, ids.slice(1).map((target, i) => [ids[i], target]));
  snapshot.nodes.forEach((node, i) => { node.x = i * 120; });
  return { snapshot, selectedNodeId: null, highlighted: new Set() };
}

function fullGraph({ snapshot, selectedNodeId, highlighted }: MinimapInput) {
  return {
    boxes: snapshot.nodes.map(({ id, x, y, width, height }) => ({ id, x, y, width, height })),
    links: snapshot.edges.map(edge => {
      const ends = edgeWorldEndpoints(snapshot, edge);
      return ends && {
        id: edge.id, x1: ends.source.x, y1: ends.source.y, x2: ends.target.x, y2: ends.target.y,
        active: selectedNodeId !== null && isEdgeHighlighted(edge, highlighted),
      };
    }),
  };
}

test("only the changed box batch and incident line batches are replaced across fresh snapshots", () => {
  const initial = fixture();
  const frame = minimapFrame(initial);
  const next = structuredClone(initial);
  next.snapshot.nodes[32].x += 100;
  const moved = minimapFrame(next, frame);
  assert.ok(frame.indices && moved.indices === frame.indices);
  assert.deepEqual(moved.boxes.map((batch, i) => batch === frame.boxes[i]), [true, false, true, true]);
  assert.deepEqual(moved.links.map((batch, i) => batch === frame.links[i]), [false, false, true, true]);
  assert.deepEqual({ boxes: moved.boxes.flat(), links: moved.links.flat() }, fullGraph(next));
  assert.deepEqual({ boxes: frame.boxes.flat(), links: frame.links.flat() }, fullGraph(initial));
  const selected = minimapFrame({ ...next, selectedNodeId: "n-1", highlighted: new Set(["n-1", "n-2"]) }, moved);
  assert.ok(selected.boxes.every((batch, i) => batch === moved.boxes[i]));
  assert.deepEqual(selected.links.map((batch, i) => batch === moved.links[i]), [false, true, true, true]);
  assert.equal(selected.links[0][1]?.active, true);
  assert.equal(minimapFrame(next, selected).links[0][1]?.active, false);
});

test("explicit anchors bypass lookup, fallback follows minification and switches back to explicit", () => {
  const input = fixture();
  for (const edge of input.snapshot.edges) {
    edge.sourcePoint = { x: 4, y: 5 };
    edge.targetPoint = { x: 6, y: 7 };
  }
  const explicit = minimapFrame(input);
  assert.equal(explicit.indices, undefined);
  const moved = structuredClone(input);
  moved.snapshot.nodes[0].x++;
  const stable = minimapFrame(moved, explicit);
  assert.ok(stable.links.every((batch, i) => batch === explicit.links[i]));
  const partial = structuredClone(moved);
  partial.snapshot.edges[0].targetPoint = null;
  const fallback = minimapFrame(partial, stable);
  assert.equal(fallback.links[0][0]?.x1, 87);
  const small = structuredClone(partial);
  small.snapshot.nodes[0].minified = true;
  const minified = minimapFrame(small, fallback);
  assert.equal(minified.links[0][0]?.x1, 85);
  const restored = minimapFrame(input, minified);
  assert.deepEqual(restored.links.flat(), fullGraph(input).links);
  const shifted = structuredClone(input);
  shifted.snapshot.edges[32].targetPoint!.y++;
  assert.deepEqual(minimapFrame(shifted, restored).links.flat(), fullGraph(shifted).links);
});

test("reorders, dangling endpoints, tail changes and duplicate IDs match the first-node lookup", () => {
  let input = fixture();
  let frame = minimapFrame(input);
  const saved = input.snapshot.nodes.at(-1)!;
  const edits: ((snapshot: OtterCanvasSnapshot) => void)[] = [
    s => s.nodes.pop(), s => s.nodes.push(saved), s => s.nodes.reverse(),
    s => s.nodes.unshift({ ...saved, x: 111 }), s => s.nodes.shift(),
    s => s.nodes.splice(32, 1), s => s.edges.reverse(), s => s.edges.splice(32),
    s => s.edges.push({ ...s.edges[0], id: "new", sourceNodeId: "missing" }),
    s => s.nodes.push({ ...saved, id: "missing" }), s => s.nodes.splice(0), s => s.edges.splice(0),
  ];
  for (const edit of edits) {
    input = structuredClone(input);
    edit(input.snapshot);
    frame = minimapFrame(input, frame);
    assert.deepEqual({ boxes: frame.boxes.flat(), links: frame.links.flat() }, fullGraph(input), String(edit));
  }
});
