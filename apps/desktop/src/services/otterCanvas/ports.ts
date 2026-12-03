// Projects Otter node input/output port badges and tip-anchored Bezier link wires into screen space.

import { edgeEndpoints } from "./layout.ts";
import { isEdgeHighlighted } from "./selection.ts";
import type {
  OtterCanvasEdge,
  OtterCanvasLayout,
  OtterCanvasLayoutNode,
  OtterCanvasPoint,
  OtterCanvasPort,
  OtterCanvasPortSide,
  OtterCanvasPortState,
  OtterCanvasProjectedPort,
  OtterCanvasProjectedWire,
} from "./types.ts";

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function fallbackPortSpecs(
  node: OtterCanvasLayoutNode,
  side: OtterCanvasPortSide,
  edges: OtterCanvasEdge[],
): Array<{ id: string; label: string; worldY: number | null; connected: boolean }> {
  const explicit = side === "input" ? node.inputPorts : node.outputPorts;
  if (Array.isArray(explicit)) {
    return explicit.map((port: OtterCanvasPort) => ({
      id: port.id,
      label: port.label || port.id,
      worldY: Number.isFinite(port.point?.y) ? port.point.y : null,
      connected: Boolean(port.connected),
    }));
  }

  const relevantEdges = side === "input"
    ? edges.filter((edge) => edge.targetNodeId === node.id)
    : edges.filter((edge) => edge.sourceNodeId === node.id);
  const connectedNamed = new Set<string>();
  let hasUntyped = false;
  for (const edge of relevantEdges) {
    const rawId = side === "input" ? edge.targetPortId : edge.sourcePortId;
    if (rawId && rawId.trim()) {
      connectedNamed.add(rawId.trim());
    } else {
      hasUntyped = true;
    }
  }

  const ids: string[] = [];
  const pushUnique = (id: string) => {
    if (id && !ids.includes(id)) ids.push(id);
  };

  if (side === "input") {
    const disabled = typeof node.params?.image === "string"
      && node.params.image.startsWith("__DISABLED__");
    if (node.kind !== "unknown" && (!disabled || relevantEdges.length > 0)) {
      pushUnique("image");
    }
    for (const named of connectedNamed) pushUnique(named);
    if (ids.length === 0 && relevantEdges.length > 0) pushUnique("input");
  } else {
    for (const named of connectedNamed) pushUnique(named);
    if (ids.length === 0 && (node.kind !== "unknown" || relevantEdges.length > 0)) {
      pushUnique("output");
    }
  }

  return ids.map((id, idx) => ({
    id,
    label: id,
    worldY: null,
    connected: connectedNamed.has(id) || (idx === 0 && hasUntyped),
  }));
}

function projectPortCenterY(
  layout: OtterCanvasLayout,
  node: OtterCanvasLayoutNode,
  worldY: number | null,
  index: number,
  count: number,
): number {
  const margin = Math.min(10, node.height / 2);
  if (worldY !== null) {
    const screenY = layout.screenOriginY + (worldY - layout.worldOriginY) * layout.scale;
    return clamp(screenY, node.y + margin, node.y + node.height - margin);
  }
  const safeScale = layout.scale > 0 && Number.isFinite(layout.scale) ? layout.scale : 1;
  const approxWorldHeight = node.height / safeScale;
  if (node.minified || approxWorldHeight <= 80) {
    return node.y + (node.height * (2 * index + 1)) / (2 * Math.max(1, count));
  }
  const railOffset = (36 + 36 * index) * safeScale;
  const maxOffset = (36 + 36 * Math.max(0, count - 1)) * safeScale;
  if (maxOffset <= node.height - margin * 2) {
    return clamp(node.y + railOffset, node.y + margin, node.y + node.height - margin);
  }
  if (count <= 1) return node.y + node.height / 2;
  const usable = Math.max(4, node.height - margin * 2);
  return node.y + margin + (usable * index) / (count - 1);
}

function buildPortBadgeGeometry(
  node: OtterCanvasLayoutNode,
  side: OtterCanvasPortSide,
  cy: number,
  scale: number,
): Pick<
  OtterCanvasProjectedPort,
  "pathD" | "socketCx" | "socketCy" | "socketRadius" | "wireTip" | "labelX" | "labelY"
> {
  const safeScale = scale > 0 && Number.isFinite(scale) ? scale : 1;
  const maxBadgeHeight = Math.max(9, Math.min(20, Math.floor(node.height * 0.44)));
  const badgeHeight = clamp(
    Math.round((node.minified ? 13 : 18) * Math.pow(Math.max(0.3, safeScale), 0.32)),
    9,
    maxBadgeHeight,
  );
  const badgeWidth = Math.max(8, Math.round(badgeHeight * 0.76));
  const hh = badgeHeight / 2;
  const socketRadius = clamp(badgeHeight * 0.14, 1.5, 2.6);

  if (side === "output") {
    const x0 = node.x + node.width;
    const shoulderX = x0 + badgeWidth * 0.56;
    const tipX = x0 + badgeWidth;
    return {
      pathD: `M ${x0} ${cy - hh} L ${shoulderX} ${cy - hh} L ${tipX} ${cy} L ${shoulderX} ${cy + hh} L ${x0} ${cy + hh} Z`,
      socketCx: x0 + badgeWidth * 0.38,
      socketCy: cy,
      socketRadius,
      wireTip: { x: tipX, y: cy },
      labelX: tipX + 5,
      labelY: cy,
    };
  }

  const x1 = node.x;
  const shoulderX = x1 - badgeWidth * 0.56;
  const tipX = x1 - badgeWidth;
  return {
    pathD: `M ${x1} ${cy - hh} L ${shoulderX} ${cy - hh} L ${tipX} ${cy} L ${shoulderX} ${cy + hh} L ${x1} ${cy + hh} Z`,
    socketCx: x1 - badgeWidth * 0.38,
    socketCy: cy,
    socketRadius,
    wireTip: { x: tipX, y: cy },
    labelX: tipX - 5,
    labelY: cy,
  };
}

export function projectCanvasPortOverlays(
  layout: OtterCanvasLayout,
  edges: OtterCanvasEdge[],
  highlighted: Set<string>,
  hasSelection: boolean,
): {
  ports: OtterCanvasProjectedPort[];
  wires: OtterCanvasProjectedWire[];
} {
  const activeInputKeys = new Set<string>();
  const activeOutputKeys = new Set<string>();
  const connectedInputKeys = new Set<string>();
  const connectedOutputKeys = new Set<string>();

  for (const edge of edges) {
    const edgeActive = hasSelection && isEdgeHighlighted(edge, highlighted);
    const outKey = `${edge.sourceNodeId}::${edge.sourcePortId ?? "__default__"}`;
    const inKey = `${edge.targetNodeId}::${edge.targetPortId ?? "__default__"}`;
    connectedOutputKeys.add(outKey);
    connectedInputKeys.add(inKey);
    if (edgeActive) {
      activeOutputKeys.add(outKey);
      activeInputKeys.add(inKey);
    }
  }

  const ports: OtterCanvasProjectedPort[] = [];
  const portLookup = new Map<string, OtterCanvasProjectedPort>();
  const firstInputByNode = new Map<string, OtterCanvasProjectedPort>();
  const firstOutputByNode = new Map<string, OtterCanvasProjectedPort>();

  for (const node of layout.nodes) {
    for (const side of ["input", "output"] as const) {
      const specs = fallbackPortSpecs(node, side, edges);
      specs.forEach((spec, idx) => {
        const cy = projectPortCenterY(layout, node, spec.worldY, idx, specs.length);
        const geom = buildPortBadgeGeometry(node, side, cy, layout.scale);
        const namedKey = `${node.id}::${spec.id}`;
        const defaultKey = `${node.id}::__default__`;
        const connectedSet = side === "input" ? connectedInputKeys : connectedOutputKeys;
        const activeSet = side === "input" ? activeInputKeys : activeOutputKeys;
        const isConnected = spec.connected
          || connectedSet.has(namedKey)
          || (idx === 0 && connectedSet.has(defaultKey));
        const isActive = activeSet.has(namedKey)
          || (idx === 0 && activeSet.has(defaultKey))
          || (hasSelection && highlighted.has(node.id) && isConnected);
        const state: OtterCanvasPortState = isActive
          ? "active"
          : isConnected
            ? "connected"
            : "idle";
        const isCustomArtPort = node.kind === "art" && spec.id !== "image" && spec.id !== "output";
        const showLabel = layout.scale >= 0.62
          && node.height >= 64
          && (specs.length > 1 || isCustomArtPort);
        const projected: OtterCanvasProjectedPort = {
          key: `${node.id}:${side}:${spec.id}`,
          nodeId: node.id,
          portId: spec.id,
          label: spec.label,
          side,
          state,
          showLabel,
          ...geom,
        };
        ports.push(projected);
        portLookup.set(`${node.id}:${side}:${spec.id}`, projected);
        if (idx === 0) {
          if (side === "input") firstInputByNode.set(node.id, projected);
          else firstOutputByNode.set(node.id, projected);
        }
      });
    }
  }

  const wires: OtterCanvasProjectedWire[] = [];
  for (const edge of edges) {
    const srcPort = (edge.sourcePortId
      ? portLookup.get(`${edge.sourceNodeId}:output:${edge.sourcePortId}`)
      : undefined) ?? firstOutputByNode.get(edge.sourceNodeId);
    const dstPort = (edge.targetPortId
      ? portLookup.get(`${edge.targetNodeId}:input:${edge.targetPortId}`)
      : undefined) ?? firstInputByNode.get(edge.targetNodeId);
    const fallback = edgeEndpoints(layout, edge);
    const source = srcPort?.wireTip ?? fallback?.source ?? null;
    const target = dstPort?.wireTip ?? fallback?.target ?? null;
    if (!source || !target) continue;

    const span = Math.abs(target.x - source.x);
    const dx = clamp(span * 0.48, 36, 180);
    const d = `M ${source.x} ${source.y} `
      + `C ${source.x + dx} ${source.y}, `
      + `${target.x - dx} ${target.y}, `
      + `${target.x} ${target.y}`;
    wires.push({
      id: edge.id,
      d,
      active: hasSelection && isEdgeHighlighted(edge, highlighted),
      source,
      target,
    });
  }

  return { ports, wires };
}
