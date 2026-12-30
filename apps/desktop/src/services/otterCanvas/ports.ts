// Projects Otter node input/output port badges and tip-anchored Bezier link wires into screen space.

import { indexedNodeLookup, wirePath, type OverlayWire } from "./edgeGeometry.ts";
import { edgeEndpoints } from "./layout.ts";
import { sameBox, sameHighlight, sameOverlay, sameTransform, type OverlayInput } from "./overlayInputs.ts";
import { labelFacesWindow, outsideNodes, type SceneWindow } from "./sceneWindow.ts";
import { isEdgeHighlighted } from "./selection.ts";
import type {
  OtterCanvasEdge,
  OtterCanvasLayout,
  OtterCanvasLayoutNode,
  OtterCanvasPort,
  OtterCanvasPortSide,
  OtterCanvasPortState,
  OtterCanvasProjectedPort,
  OtterCanvasProjectedWire,
} from "./types.ts";

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

// Explicit port arrays (including empty ones) need no inference or adjacency index.
function inferredEdges(edges: OtterCanvasEdge[], side: OtterCanvasPortSide) {
  let byNode: Map<string, OtterCanvasEdge[]> | undefined;
  return (nodeId: string) => {
    if (!byNode) {
      byNode = new Map();
      for (const edge of edges) {
        const id = side === "input" ? edge.targetNodeId : edge.sourceNodeId;
        const group = byNode.get(id);
        if (group) group.push(edge);
        else byNode.set(id, [edge]);
      }
    }
    return byNode.get(nodeId) ?? [];
  };
}

function fallbackPortSpecs(
  node: OtterCanvasLayoutNode,
  side: OtterCanvasPortSide,
  edgesForNode: (nodeId: string) => OtterCanvasEdge[],
): Array<{ id: string; label: string; connected: boolean }> {
  const explicit = side === "input" ? node.inputPorts : node.outputPorts;
  if (Array.isArray(explicit)) {
    return explicit.map((port: OtterCanvasPort) => ({
      id: port.id,
      label: port.label || port.id,
      connected: Boolean(port.connected),
    }));
  }

  const relevantEdges = edgesForNode(node.id);
  const connectedNamed = new Set<string>();
  let hasUntyped = false;
  for (const edge of relevantEdges) {
    const id = (side === "input" ? edge.targetPortId : edge.sourcePortId)?.trim();
    if (id) connectedNamed.add(id);
    else hasUntyped = true;
  }

  const ids: string[] = [];
  if (side === "input") {
    const disabled = typeof node.params?.image === "string"
      && node.params.image.startsWith("__DISABLED__");
    if (node.kind !== "unknown" && (!disabled || relevantEdges.length > 0)) {
      ids.push("image");
    }
  }
  // Named ids are already unique; only the synthetic leading image can overlap.
  for (const named of connectedNamed) {
    if (named !== ids[0]) ids.push(named);
  }
  if (!ids.length && (relevantEdges.length || (side === "output" && node.kind !== "unknown"))) {
    ids.push(side);
  }

  return ids.map((id, idx) => ({
    id,
    label: id,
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

const SHOULDER_PERCENT = 56;
function badgePath(x: number, cy: number, width: number, hh: number) {
  const shoulder = x + width * (SHOULDER_PERCENT / 100);
  return `M ${x} ${cy - hh} L ${shoulder} ${cy - hh} L ${x + width} ${cy} L ${shoulder} ${cy + hh} L ${x} ${cy + hh} Z`;
}

// A badge has only 12 integer heights per side. Share the local path and
// socket offsets, never node data or positions from a previous viewport.
const MIN_BADGE = 9, MAX_BADGE = 20;
function badgeShapes(direction: number) {
  return Array.from({ length: MAX_BADGE - MIN_BADGE + 1 }, (_, i) => {
    const height = MIN_BADGE + i;
    const width = direction * Math.max(8, Math.round(height * 0.76));
    const shoulder = width * SHOULDER_PERCENT / 100, tip = width * (100 - SHOULDER_PERCENT) / 100;
    const outline = `h${shoulder}l${tip} ${height / 2}l${-tip} ${height / 2}h${-shoulder}Z`;
    return Object.freeze({ height, width, outline, pathD: badgePath(0, 0, width, height / 2),
      socketCx: width * 0.38, socketRadius: clamp(height * 0.14, 1.5, 2.6) });
  });
}
const shapes = { input: badgeShapes(-1), output: badgeShapes(1) };
const MAX_BADGE_WIDTH = shapes.output[MAX_BADGE - MIN_BADGE].width;

function projectBadge(
  node: OtterCanvasLayoutNode,
  slot: PortSlot,
  state: OtterCanvasPortState,
  cy: number,
  desiredHeight: number,
  showLabel: boolean,
): OverlayPort {
  const { side } = slot;
  const maxBadgeHeight = clamp(Math.floor(node.height * 0.44), MIN_BADGE, MAX_BADGE);
  const badgeHeight = clamp(desiredHeight, MIN_BADGE, maxBadgeHeight);
  const shape = shapes[side][badgeHeight - MIN_BADGE];
  const badgeX = side === "output" ? node.x + node.width : node.x;
  const tipX = badgeX + shape.width;
  return {
    key: slot.key, nodeId: node.id, portId: slot.portId, label: slot.label, side, state,
    showLabel, badgeX, shape,
    socketCx: badgeX + shape.socketCx,
    socketCy: cy,
    socketRadius: shape.socketRadius,
    wireTip: { x: tipX, y: cy },
    labelX: tipX + (side === "output" ? 5 : -5),
    labelY: cy,
  };
}

interface PortSlot {
  nodeIndex: number;
  side: OtterCanvasPortSide;
  index: number;
  count: number;
  key: string;
  portId: string;
  label: string;
  connected: boolean;
}

// Keep stable array positions, not references to node payloads or earlier frames.
function bindOverlay(layout: OtterCanvasLayout, edges: OtterCanvasEdge[]) {
  const connectedInputKeys = new Set<string>();
  const connectedOutputKeys = new Set<string>();

  for (const edge of edges) {
    connectedOutputKeys.add(`${edge.sourceNodeId}::${edge.sourcePortId ?? "__default__"}`);
    connectedInputKeys.add(`${edge.targetNodeId}::${edge.targetPortId ?? "__default__"}`);
  }

  const slots: PortSlot[] = [];
  const portLookup = new Map<string, number>();
  const firstInputByNode = new Map<string, number>();
  const firstOutputByNode = new Map<string, number>();
  const adjacent = { input: inferredEdges(edges, "input"), output: inferredEdges(edges, "output") };

  for (const [nodeIndex, node] of layout.nodes.entries()) {
    for (const side of ["input", "output"] as const) {
      const specs = fallbackPortSpecs(node, side, adjacent[side]);
      specs.forEach((spec, idx) => {
        const namedKey = `${node.id}::${spec.id}`;
        const defaultKey = `${node.id}::__default__`;
        const connectedSet = side === "input" ? connectedInputKeys : connectedOutputKeys;
        const connected = spec.connected
          || connectedSet.has(namedKey)
          || (idx === 0 && connectedSet.has(defaultKey));
        const key = `${node.id}:${side}:${spec.id}`;
        const slot = slots.length;
        slots.push({ nodeIndex, side, index: idx, count: specs.length, key, portId: spec.id, label: spec.label, connected });
        portLookup.set(key, slot);
        if (idx === 0) {
          if (side === "input") firstInputByNode.set(node.id, slot);
          else firstOutputByNode.set(node.id, slot);
        }
      });
    }
  }

  const bindings = edges.map(edge => {
    const srcPort = (edge.sourcePortId
      ? portLookup.get(`${edge.sourceNodeId}:output:${edge.sourcePortId}`)
      : undefined) ?? firstOutputByNode.get(edge.sourceNodeId);
    const dstPort = (edge.targetPortId
      ? portLookup.get(`${edge.targetNodeId}:input:${edge.targetPortId}`)
      : undefined) ?? firstInputByNode.get(edge.targetNodeId);
    return { srcPort, dstPort };
  });
  return { slots, bindings };
}

type Plan = ReturnType<typeof bindOverlay>;

// A highlighted wire already requires both nodes. Connected ports light up
// even if only one end is selected. Keep masks in original order, before culling.
function overlayHighlight(layout: OtterCanvasLayout, edges: OtterCanvasEdge[], highlighted: Set<string>) {
  return {
    nodes: layout.nodes.map(node => highlighted.has(node.id)),
    wires: edges.map(edge => isEdgeHighlighted(edge, highlighted)),
  };
}

type Highlight = ReturnType<typeof overlayHighlight> | null;

function anchorY(node: OtterCanvasLayoutNode, slot: PortSlot) {
  const explicit = slot.side === "input" ? node.inputPorts : node.outputPorts;
  if (!Array.isArray(explicit)) return null;
  const y = explicit[slot.index].point?.y;
  return y !== undefined && Number.isFinite(y) ? y : null;
}

export type OverlayPort = Omit<OtterCanvasProjectedPort, "pathD"> & {
  badgeX: number;
  shape: typeof shapes.input[number];
};

// Only detail views and the public screen-space projection need an absolute
// polygon. A dense overview can move the entire badge with one translation.
export function absoluteBadgePath({ badgeX, socketCy, shape }: OverlayPort) {
  return badgePath(badgeX, socketCy, shape.width, shape.height / 2);
}

export function projectedPort(port: OverlayPort): OtterCanvasProjectedPort {
  const { badgeX, shape, ...fields } = port;
  return { ...fields, pathD: absoluteBadgePath(port) };
}

interface OverlayFrame {
  input: OverlayInput;
  plan: Plan;
  highlight: Highlight;
  clip: SceneWindow | null;
  bySlot: (OverlayPort | undefined)[];
  ports: OverlayPort[];
  wires: OverlayWire[];
  wireCount: number;
}

function showsLabel(node: OtterCanvasLayoutNode, slot: PortSlot, scale: number) {
  return scale >= 0.62 && node.height >= 64 && (slot.count > 1 ||
    (node.kind === "art" && slot.portId !== "image" && slot.portId !== "output"));
}

function project(layout: OtterCanvasLayout, edges: OtterCanvasEdge[], plan: Plan, highlight: Highlight,
  previous?: OverlayFrame, clip: SceneWindow | null = null) {
  const prior = previous && sameTransform(layout, previous.input.layout) ? previous : undefined;
  const outside = clip && outsideNodes(clip, layout.nodes, MAX_BADGE_WIDTH);
  const safeScale = layout.scale > 0 && Number.isFinite(layout.scale) ? layout.scale : 1;
  const badgeScale = Math.pow(Math.max(0.3, safeScale), 0.32);
  const compactHeight = Math.round(13 * badgeScale), regularHeight = Math.round(18 * badgeScale);
  const ports: OverlayPort[] = [];
  // Keep bindings indexed by original slot even when nearby badges are a
  // compact subset. A crossing wire can still demand either distant tip.
  const bySlot = outside ? new Array<OverlayPort | undefined>(plan.slots.length) : ports;
  function projectSlot(i: number): OverlayPort {
    const slot = plan.slots[i];
    const { nodeIndex, index, count } = slot;
    const node = layout.nodes[nodeIndex];
    const state = !slot.connected ? "idle" : highlight?.nodes[nodeIndex] ? "active" : "connected";
    const worldY = anchorY(node, slot);
    const cached = prior?.bySlot[i];
    if (prior && cached) {
      const old = prior.input.layout.nodes[nodeIndex];
      if (node === old || (sameBox(node, old) && worldY === anchorY(old, slot))) {
        return cached.state === state ? cached : { ...cached, state };
      }
    }
    const cy = projectPortCenterY(layout, node, worldY, index, count);
    return projectBadge(node, slot, state, cy, node.minified ? compactHeight : regularHeight, showsLabel(node, slot, layout.scale));
  }
  for (let i = 0; i < plan.slots.length; i++) {
    const slot = plan.slots[i];
    const mask = outside?.[slot.nodeIndex];
    if (mask && !(labelFacesWindow(mask, slot.side) && showsLabel(layout.nodes[slot.nodeIndex], slot, layout.scale))) continue;
    const port = projectSlot(i);
    if (outside) bySlot[i] = port;
    ports.push(port);
  }

  const wires: OverlayWire[] = [];
  let wireCount = edges.length;
  const lookup = indexedNodeLookup(layout.nodes);
  // Dangling edges may have been omitted from the previous output. Never shift
  // the correspondence between edge indices and the compact visible wire list.
  const oldWires = prior?.wires.length === edges.length ? prior.wires : undefined;
  for (let i = 0; i < edges.length; i++) {
    const edge = edges[i];
    const binding = plan.bindings[i];
    const { srcPort: src, dstPort: dst } = binding;
    if (outside && src !== undefined && dst !== undefined &&
        (outside[plan.slots[src].nodeIndex] & outside[plan.slots[dst].nodeIndex])) continue;
    const srcPort = src === undefined ? undefined : (bySlot[src] ??= projectSlot(src));
    const dstPort = dst === undefined ? undefined : (bySlot[dst] ??= projectSlot(dst));
    const fallback = srcPort && dstPort ? null : edgeEndpoints(layout, edge, lookup);
    const source = srcPort?.wireTip ?? fallback?.source ?? null;
    const target = dstPort?.wireTip ?? fallback?.target ?? null;
    if (!source || !target) {
      wireCount--;
      continue;
    }

    const active = highlight?.wires[i] ?? false;
    const old = oldWires?.[i];
    if (old && old.active === active &&
      (srcPort ? old.source === source : old.source.x === source.x && old.source.y === source.y) &&
      (dstPort ? old.target === target : old.target.x === target.x && old.target.y === target.y)) {
      wires.push(old);
      continue;
    }

    wires.push({ id: edge.id, active, source, target });
  }

  return { ports, wires, wireCount, bySlot };
}

export function projectOverlayFrame(input: OverlayInput, previous?: OverlayFrame, clip: SceneWindow | null = null): OverlayFrame {
  const { layout, edges, highlighted, selectedNodeId } = input;
  const reusable = previous && sameOverlay(previous.input, input, "topology") ? previous : undefined;
  const plan = reusable?.plan ?? bindOverlay(layout, edges);
  const highlight = selectedNodeId === null ? null : reusable && sameHighlight(reusable.input, input)
    ? reusable.highlight : overlayHighlight(layout, edges, highlighted);
  return { input, plan, highlight, clip, ...project(layout, edges, plan, highlight, reusable, clip) };
}

export function projectCanvasPortOverlays(
  layout: OtterCanvasLayout,
  edges: OtterCanvasEdge[],
  highlighted: Set<string>,
  hasSelection: boolean,
) {
  const highlight = hasSelection ? overlayHighlight(layout, edges, highlighted) : null;
  const { ports, wires } = project(layout, edges, bindOverlay(layout, edges), highlight);
  return {
    ports: ports.map(projectedPort),
    wires: wires.map((wire): OtterCanvasProjectedWire => ({
      id: wire.id, d: wirePath(wire), active: wire.active, source: wire.source, target: wire.target,
    })),
  };
}
