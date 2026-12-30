// One immutable frame. Batches hold compact world geometry, never closures over past snapshots.
import { sameBox, sameHighlight } from "./overlayInputs.ts";
import { edgeWorldEndpoints, isEdgeHighlighted } from "./selection.ts";
import type { OtterCanvasEdge, OtterCanvasNode, OtterCanvasSnapshot } from "./types.ts";

export interface MinimapInput {
  snapshot: OtterCanvasSnapshot;
  selectedNodeId: string | null;
  highlighted: Set<string>;
}

export interface MapLine {
  id: string;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  active: boolean;
}

export type MapBox = Pick<OtterCanvasNode, "id" | "x" | "y" | "width" | "height">;

interface MinimapFrame {
  input: MinimapInput;
  indices: ReadonlyMap<string, number> | undefined;
  boxes: MapBox[][];
  links: (MapLine | null)[][];
}

// Batch by input slot, including dangling edges. Copy only batches containing changes.
const SIZE = 32;

function batches<T>(length: number, prior: T[][] | undefined, update: (i: number, old: T | undefined) => T) {
  const result: T[][] = [];
  for (let start = 0; start < length; start += SIZE) {
    const old = prior?.[result.length];
    const count = Math.min(SIZE, length - start);
    let batch = old?.length === count ? old : new Array<T>(count);
    for (let j = 0; j < count; j++) {
      const item = update(start + j, old?.[j]);
      if (batch === old) {
        if (item === old[j]) continue;
        batch = old.slice();
      }
      batch[j] = item;
    }
    result.push(batch);
  }
  return result;
}

function sameLine(edge: OtterCanvasEdge, old: OtterCanvasEdge, moved: Set<string>) {
  if (edge.id !== old.id || edge.sourceNodeId !== old.sourceNodeId || edge.targetNodeId !== old.targetNodeId) return false;
  if (edge.sourcePoint && edge.targetPoint) {
    return old.sourcePoint?.x === edge.sourcePoint.x && old.sourcePoint?.y === edge.sourcePoint.y &&
      old.targetPoint?.x === edge.targetPoint.x && old.targetPoint?.y === edge.targetPoint.y;
  }
  return !(old.sourcePoint && old.targetPoint) && !moved.has(edge.sourceNodeId) && !moved.has(edge.targetNodeId);
}

export function minimapFrame(input: MinimapInput, previous?: MinimapFrame): MinimapFrame {
  const { snapshot, selectedNodeId, highlighted } = input;
  const prior = previous?.input.snapshot;
  let indices = prior?.nodes.length === snapshot.nodes.length ? previous?.indices : undefined;
  const moved = new Set<string>();
  const boxes = batches(snapshot.nodes.length, previous?.boxes, (i, old) => {
    const node = snapshot.nodes[i];
    const before = prior?.nodes[i];
    if (old && before && sameBox(node, before)) return old;
    if (node.id !== before?.id) indices = undefined;
    if (prior) {
      moved.add(node.id);
      if (before) moved.add(before.id);
    }
    const { id, x, y, width, height } = node;
    return { id, x, y, width, height };
  });
  // A removed tail can invalidate fallback edges even when all remaining boxes match.
  if (prior) {
    for (let i = snapshot.nodes.length; i < prior.nodes.length; i++) moved.add(prior.nodes[i].id);
  }

  // Fallback anchors need current nodes. Reuse only the id-to-slot map while
  // order is stable, and never build one for graphs with explicit anchors only.
  const lookup = (id: string) => {
    if (!indices) {
      const index = new Map<string, number>();
      snapshot.nodes.forEach((node, i) => {
        if (!index.has(node.id)) index.set(node.id, i);
      });
      indices = index;
    }
    const i = indices.get(id);
    return i === undefined ? undefined : snapshot.nodes[i];
  };
  const selectionStable = previous && sameHighlight(previous.input, input);
  const links = batches(snapshot.edges.length, previous?.links, (i, old) => {
    const edge = snapshot.edges[i];
    const before = prior?.edges[i];
    if (old !== undefined && before && sameLine(edge, before, moved)) {
      if (old === null || selectionStable) return old;
      const active = selectedNodeId !== null && isEdgeHighlighted(edge, highlighted);
      return active === old.active ? old : { ...old, active };
    }
    const endpoints = edgeWorldEndpoints(snapshot, edge, lookup);
    if (!endpoints) return null;
    const { source, target } = endpoints;
    return {
      id: edge.id, x1: source.x, y1: source.y, x2: target.x, y2: target.y,
      active: selectedNodeId !== null && isEdgeHighlighted(edge, highlighted),
    };
  });
  return { input, boxes, links, indices };
}
