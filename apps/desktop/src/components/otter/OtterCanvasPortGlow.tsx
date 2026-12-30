// Only the fixed-color shadow is rasterized. The outline, socket, selection
// and label remain at their original vector coordinates and paint order.
import type { OverlayPort } from "../../services/otterCanvas/ports.ts";

type Shape = OverlayPort["shape"];
const SIZE = 64;
const RESOLUTION = 2;
const images = new WeakMap<Shape, string>();

function glowImage(shape: Shape) {
  const cached = images.get(shape);
  if (cached) return cached;
  const mask = document.createElement("canvas"), tile = document.createElement("canvas");
  mask.width = mask.height = tile.width = tile.height = SIZE * RESOLUTION;
  const source = mask.getContext("2d"), output = tile.getContext("2d");
  if (!source || !output || !("filter" in output)) return null;

  // Match the alpha of the connected badge's fill and rounded stroke. The
  // largest silhouette has at least 21px padding around the 6px blur.
  source.scale(RESOLUTION, RESOLUTION);
  source.translate((SIZE - shape.width) / 2, SIZE / 2);
  source.lineWidth = 1.25;
  source.lineJoin = "round";
  source.fillStyle = "#22d3ee";
  source.strokeStyle = "rgba(34, 211, 238, .95)";
  const path = new Path2D(shape.pathD);
  source.fill(path);
  source.stroke(path);
  output.filter = `blur(${6 * RESOLUTION}px)`;
  output.globalAlpha = .6;
  output.drawImage(mask, 0, 0);
  const url = tile.toDataURL();
  if (!url.startsWith("data:image/png;")) return null;
  images.set(shape, url);
  return url;
}

// The projection interns 12 shapes per side. Keep only their PNGs, not
// canvases or graph data. Stable slots avoid changing hundreds of marker
// references together when a zoom changes the common badge height.
export function portGlows(ports: OverlayPort[], prefix: string, onError: () => void) {
  if (ports.length < 256 || typeof Path2D !== "function") return null;
  const counts = new Map<Shape, number>();
  for (const { shape, state } of ports) {
    if (state === "connected") counts.set(shape, (counts.get(shape) ?? 0) + 1);
  }
  const markers = new Map<Shape, string>();
  const definitions = [];
  for (const [shape, count] of counts) {
    // Don't pay a synchronous PNG encode for a rare height on mixed rails.
    if (count < 64) continue;
    const href = glowImage(shape);
    if (!href) return null;
    const id = `${prefix}-${markers.size}`;
    markers.set(shape, `url(#${id})`);
    // The path starts at the top of the vertical base, not at its center.
    definitions.push(<marker key={id} id={id} markerUnits="userSpaceOnUse" orient="0"
      markerWidth={SIZE} markerHeight={SIZE} refX={(SIZE - shape.width) / 2} refY={(SIZE - shape.height) / 2}>
      <image width={SIZE} height={SIZE} href={href} onError={onError} />
    </marker>);
  }
  return markers.size ? { markers, definitions } : null;
}
