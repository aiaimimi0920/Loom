// Shared by the world-space minimap and screen-space overlay. Never mix their node arrays.
import type { OtterCanvasEdge, OtterCanvasEdgeEndpoints, OtterCanvasNode, OtterCanvasProjectedWire } from "./types.ts";

type NodeLookup = (id: string) => OtterCanvasNode | undefined;

// The path builder and its conservative visibility test must use identical handles.
export const MAX_WIRE_HANDLE = 180;

export function wireHandle(sourceX: number, targetX: number) {
  return Math.min(MAX_WIRE_HANDLE, Math.max(36, Math.abs(targetX - sourceX) * 0.48));
}

// Endpoint geometry is enough for culling. Only mounted wires (or callers
// explicitly requesting the full projection) need the SVG string.
export type OverlayWire = Omit<OtterCanvasProjectedWire, "d">;

export function wirePath({ source, target }: OverlayWire) {
  const dx = wireHandle(source.x, target.x);
  return `M ${source.x} ${source.y} `
    + `C ${source.x + dx} ${source.y}, `
    + `${target.x - dx} ${target.y}, `
    + `${target.x} ${target.y}`;
}

// Most daemon edges already have both endpoints. Only index on the first fallback in a batch.
export function indexedNodeLookup(nodes: OtterCanvasNode[]): NodeLookup {
  let index: Map<string, OtterCanvasNode> | undefined;
  return (id) => {
    if (!index) {
      index = new Map();
      for (const node of nodes) {
        if (!index.has(node.id)) index.set(node.id, node);
      }
    }
    return index.get(id);
  };
}

export function nodeEdgeEndpoints(edge: OtterCanvasEdge, lookup: NodeLookup): OtterCanvasEdgeEndpoints | null {
  const source = lookup(edge.sourceNodeId);
  const target = lookup(edge.targetNodeId);
  if (!source || !target) return null;
  return {
    source: {
      x: source.x + source.width + (source.minified ? 4 : 6),
      y: source.y + source.height / 2,
    },
    target: {
      x: target.x - (target.minified ? 4 : 6),
      y: target.y + target.height / 2,
    },
  };
}
