// Topology determines port order, connectivity and wire bindings. Moving an
// anchor or recoloring a selection only invalidates the drawing, not those bindings.
import type { OtterCanvasEdge, OtterCanvasLayout, OtterCanvasNode, OtterCanvasPort } from "./types.ts";

export interface OverlayInput {
  layout: OtterCanvasLayout;
  edges: OtterCanvasEdge[];
  selectedNodeId: string | null;
  highlighted: Set<string>;
}

type Highlight = Pick<OverlayInput, "selectedNodeId" | "highlighted">;

export function sameHighlight(a: Highlight, b: Highlight) {
  if (a.selectedNodeId === null || b.selectedNodeId === null) return a.selectedNodeId === b.selectedNodeId;
  if (a.highlighted === b.highlighted) return true;
  if (a.highlighted.size !== b.highlighted.size) return false;
  for (const id of a.highlighted) if (!b.highlighted.has(id)) return false;
  return true;
}

export function sameBox(a: OtterCanvasNode, b: OtterCanvasNode) {
  return a.id === b.id && a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height &&
    a.minified === b.minified;
}

export function sameEdges(a: OtterCanvasEdge[], b: OtterCanvasEdge[], includePoints = true) {
  return a === b || (a.length === b.length && a.every((edge, i) => {
    const other = b[i];
    return edge.id === other.id && edge.sourceNodeId === other.sourceNodeId && edge.targetNodeId === other.targetNodeId &&
      edge.sourcePortId === other.sourcePortId && edge.targetPortId === other.targetPortId && (!includePoints || (
        edge.sourcePoint?.x === other.sourcePoint?.x && edge.sourcePoint?.y === other.sourcePoint?.y &&
        edge.targetPoint?.x === other.targetPoint?.x && edge.targetPoint?.y === other.targetPoint?.y
      ));
  }));
}

function samePorts(a: OtterCanvasPort[] | null | undefined, b: OtterCanvasPort[] | null | undefined, geometry: boolean) {
  // Missing means infer from adjacent edges; an explicit empty array suppresses inference.
  if (a === b) return true;
  if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
  return a.every((port, i) => {
    const other = b[i];
    return port.id === other.id && port.label === other.label && port.connected === other.connected &&
      (!geometry || port.point?.y === other.point?.y);
  });
}

export function sameTransform(a: OtterCanvasLayout, b: OtterCanvasLayout) {
  return a.scale === b.scale && a.worldOriginX === b.worldOriginX && a.worldOriginY === b.worldOriginY &&
    a.screenOriginX === b.screenOriginX && a.screenOriginY === b.screenOriginY;
}

export function sameOverlay(a: OverlayInput, b: OverlayInput, mode: "drawing" | "topology" = "drawing") {
  const geometry = mode === "drawing";
  if (geometry && !sameHighlight(a, b)) return false;
  const left = a.layout, right = b.layout;
  if (left !== right) {
    if (geometry && !sameTransform(left, right)) return false;
    if (left.nodes.length !== right.nodes.length || !left.nodes.every((node, i) => {
      const other = right.nodes[i];
      return (geometry ? sameBox(node, other) : node.id === other.id) && node.kind === other.kind &&
        node.params?.image === other.params?.image && samePorts(node.inputPorts, other.inputPorts, geometry) &&
        samePorts(node.outputPorts, other.outputPorts, geometry);
    })) return false;
  }
  return sameEdges(a.edges, b.edges, geometry);
}
