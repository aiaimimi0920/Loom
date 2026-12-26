// Owns pipeline selection, highlighting, and world-space fallback edge geometry.

import { nodeEdgeEndpoints } from "./edgeGeometry.ts";
import type {
  OtterCanvasEdge,
  OtterCanvasEdgeEndpoints,
  OtterCanvasSnapshot,
} from "./types.ts";

export function connectedNodeIds(
  snapshot: OtterCanvasSnapshot,
  nodeId: string | null,
): Set<string> {
  const result = new Set<string>();
  if (!nodeId) return result;
  const selectedNode = snapshot.nodes.find((node) => node.id === nodeId);
  if (!selectedNode) return result;
  if (selectedNode.componentId) {
    return new Set(
      snapshot.nodes
        .filter((node) => node.componentId === selectedNode.componentId)
        .map((node) => node.id),
    );
  }
  const adjacency = new Map<string, string[]>();
  const link = (from: string, to: string) => {
    const list = adjacency.get(from) ?? [];
    list.push(to);
    adjacency.set(from, list);
  };
  for (const edge of snapshot.edges) {
    link(edge.sourceNodeId, edge.targetNodeId);
    link(edge.targetNodeId, edge.sourceNodeId);
  }
  const queue = [nodeId];
  let queueIndex = 0;
  result.add(nodeId);
  while (queueIndex < queue.length) {
    const current = queue[queueIndex];
    queueIndex += 1;
    for (const neighbor of adjacency.get(current) ?? []) {
      if (!result.has(neighbor)) {
        result.add(neighbor);
        queue.push(neighbor);
      }
    }
  }
  return result;
}

export function edgeWorldEndpoints(
  snapshot: OtterCanvasSnapshot,
  edge: OtterCanvasEdge,
  lookup = (id: string) => snapshot.nodes.find(node => node.id === id),
): OtterCanvasEdgeEndpoints | null {
  if (edge.sourcePoint && edge.targetPoint) {
    return { source: edge.sourcePoint, target: edge.targetPoint };
  }
  return nodeEdgeEndpoints(edge, lookup);
}

export function isEdgeHighlighted(edge: OtterCanvasEdge, highlighted: Set<string>): boolean {
  return highlighted.has(edge.sourceNodeId) && highlighted.has(edge.targetNodeId);
}

export function retainOtterCanvasSelection(
  selectedNodeId: string | null,
  snapshot: OtterCanvasSnapshot,
): string | null {
  return selectedNodeId && snapshot.nodes.some((node) => node.id === selectedNodeId)
    ? selectedNodeId
    : null;
}
