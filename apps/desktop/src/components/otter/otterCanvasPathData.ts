// Only serialized SVG overview batches use subpixel coordinates. Keep layout,
// visibility, public projections and the individually decorated wires exact.
import { wireHandle, type OverlayWire } from "../../services/otterCanvas/edgeGeometry.ts";

// Keep huge offscreen coordinates exact. Inside this bound, the rounded
// ten-thousandths fit safely in an integer and never need exponent notation.
const ROUND_LIMIT = 1e9;

// Split four fractional digits into two pairs. The tables contain no scene
// data and avoid converting thousands of distinct doubles back to decimal.
const hundredths = Array.from({ length: 100 }, (_, i) => i < 10 ? `.0${i}` : `.${i}`);
const remainder = Array.from({ length: 100 }, (_, i) =>
  String(i).padStart(2, "0").replace(/0$/, ""));

export function svgCoordinate(value: number) {
  if (!(Math.abs(value) < ROUND_LIMIT)) return String(value);
  // Round signed input before taking the magnitude: negative ties round up.
  const ticks = Math.round(value * 1e4);
  const magnitude = Math.abs(ticks), fraction = magnitude % 1e4;
  if (fraction % 100 === 0) return String(ticks / 1e4);
  return (ticks < 0 ? "-" : "") + Math.floor(magnitude / 1e4)
    + hundredths[Math.floor(fraction / 100)] + remainder[fraction % 100];
}

export function columnText(value: number, cache: Map<number, string>) {
  const rounded = Math.abs(value) < ROUND_LIMIT ? Math.round(value * 1e4) / 1e4 : value;
  if (cache.size >= 256) return String(rounded);
  const known = cache.get(rounded);
  if (known !== undefined) return known;
  const text = String(rounded);
  cache.set(rounded, text);
  return text;
}

export function batchPaths(
  wires: OverlayWire[],
  { start, end }: { start: number; end: number },
  arrowWidth: number | null,
) {
  // SVG marker-end only marks the final subpath. The cubic's last handle
  // always points right, so repeat the marker triangle in stroke-width units.
  const triangle = arrowWidth === null ? "" :
    `l${svgCoordinate(-9 * arrowWidth)} ${svgCoordinate(-3.1 * arrowWidth)}v${svgCoordinate(6.2 * arrowWidth)}Z`;
  let curves = "", arrows = "";
  // Consecutive targets on a horizontal rail reuse the same ordinate.
  let lastY = NaN, lastText = "";
  for (let i = start; i < end; i++) {
    const { source, target } = wires[i];
    const dx = wireHandle(source.x, target.x);
    const endY = target.y === lastY ? lastText : svgCoordinate(target.y);
    const y = source.y === target.y ? endY : svgCoordinate(source.y);
    lastY = target.y;
    lastText = endY;
    curves += `M${svgCoordinate(source.x)} ${y}C${svgCoordinate(source.x + dx)} ${y} `
      + `${svgCoordinate(target.x - dx)} ${endY} ${svgCoordinate(target.x)} ${endY}`;
    if (arrowWidth !== null) arrows += `M${svgCoordinate(target.x + 1.2 * arrowWidth)} ${endY}${triangle}`;
  }
  return { curves, arrows };
}
