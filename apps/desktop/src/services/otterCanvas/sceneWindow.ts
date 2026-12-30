// Only trim the rendered scene, never the graph used for routing, selection or the minimap.
import { MAX_WIRE_HANDLE, wireHandle, type OverlayWire } from "./edgeGeometry.ts";
import type { OtterCanvasLayoutNode, OtterCanvasProjectedPort } from "./types.ts";

export interface SceneWindow {
  x: number;
  y: number;
  width: number;
  height: number;
  left: number;
  top: number;
  right: number;
  bottom: number;
  detailScale: number;
  panMargin: number;
}

export const OVERLAY_OVERVIEW_SCALE = .5;

// Leave room for CSS min sizes, selected shadows, arrowheads and port badges.
// Recenter only after a substantial pan, including when reversing across a boundary.
const PAN_MARGIN = 112;
const ZOOM_MARGIN = 52;
const SVG_BLEED = 64;
const OVERSCAN = PAN_MARGIN + 96;

export function sceneWindow(previous: SceneWindow | null, x: number, y: number, width: number, height: number,
  overlayScale = 0): SceneWindow | null {
  if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(width) || !Number.isFinite(height) ||
      width <= 0 || height <= 0) return null;
  const detailScale = Number.isFinite(overlayScale) && overlayScale > 0 ? overlayScale : 0;
  const sameSize = previous && previous.width === width && previous.height === height;
  const sameView = sameSize && previous.detailScale === detailScale;
  if (sameView && Math.abs(previous.x - x) <= previous.panMargin &&
      Math.abs(previous.y - y) <= previous.panMargin) return previous;
  // Zoom invalidates SVG geometry on every step. Keep one keyboard pan plus
  // 64px of paint bleed, then amortize longer pans with the usual wide window.
  const zoom = detailScale !== 0 && !sameView;
  const panMargin = zoom ? ZOOM_MARGIN : PAN_MARGIN;
  const overscan = detailScale ? panMargin + SVG_BLEED : OVERSCAN;
  // Keep the same world region through nearby zoom steps to avoid cycling
  // keyed groups. Never retain less paint bleed or more than a full window.
  if (zoom && sameSize && previous.panMargin === ZOOM_MARGIN) {
    const factor = detailScale / previous.detailScale;
    const left = previous.left * factor, top = previous.top * factor;
    const right = previous.right * factor, bottom = previous.bottom * factor;
    const margins = [x - left, y - top, right - x - width, bottom - y - height];
    if (Math.min(...margins) >= overscan && Math.max(...margins) <= OVERSCAN) {
      return { x, y, width, height, detailScale, panMargin, left, top, right, bottom };
    }
  }
  return { x, y, width, height, detailScale, panMargin, left: x - overscan, top: y - overscan,
    right: x + width + overscan, bottom: y + height + overscan };
}

export function includesNode(box: SceneWindow, node: OtterCanvasLayoutNode) {
  return node.x <= box.right && node.x + node.width >= box.left &&
    node.y <= box.bottom && node.y + node.height >= box.top;
}

const LEFT = 1, RIGHT = 2, ABOVE = 4, BELOW = 8;

// Reject only nodes whose tips and both possible cubic handles are outside
// the same half-plane. A short multi-port rail can extend up to 4px below
// the box. Unbounded labels facing the window still need exact projection.
export function outsideNodes(box: SceneWindow, nodes: OtterCanvasLayoutNode[], maxBadgeWidth: number) {
  const reach = MAX_WIRE_HANDLE + maxBadgeWidth;
  const masks = new Uint8Array(nodes.length);
  let any = false;
  for (let i = 0; i < nodes.length; i++) {
    const node = nodes[i];
    const x = node.x + node.width + reach < box.left ? LEFT : node.x - reach > box.right ? RIGHT : 0;
    const y = node.y + node.height + 4 < box.top ? ABOVE : node.y > box.bottom ? BELOW : 0;
    masks[i] = x | y;
    if (x || y) any = true;
  }
  return any ? masks : null;
}

export function labelFacesWindow(mask: number, side: OtterCanvasProjectedPort["side"]) {
  return mask === (side === "input" ? RIGHT : LEFT);
}

export function includesPort(box: SceneWindow, port: Pick<OtterCanvasProjectedPort, "socketCx" | "socketCy" | "showLabel" | "side">) {
  if (port.socketCy < box.top || port.socketCy > box.bottom) return false;
  // Labels are not width-limited. Keep them when they face into the window.
  if (port.socketCx < box.left) return port.showLabel && port.side === "output";
  if (port.socketCx > box.right) return port.showLabel && port.side === "input";
  return true;
}

export function includesWire(box: SceneWindow, { source, target }: OverlayWire) {
  if (Math.max(source.y, target.y) < box.top || Math.min(source.y, target.y) > box.bottom) return false;
  // The cubic lies inside its control hull, even for reverse links and self-loops.
  const dx = wireHandle(source.x, target.x);
  return Math.max(source.x + dx, target.x) >= box.left && Math.min(source.x, target.x - dx) <= box.right;
}
