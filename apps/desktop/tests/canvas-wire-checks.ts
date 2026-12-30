import type { OtterCanvasProjectedWire } from "../src/services/otterCanvas/types";

// Count painted links, not SVG groups. Compare every subpath with the public
// projection when the caller also has the exact screen-space layout.
export function checkCanvasWires(host: Element, expected?: OtterCanvasProjectedWire[]) {
  let total = 0, active = 0;
  for (const group of host.querySelectorAll(".otter-canvas-wire-group")) {
    const edge = group.querySelector(".otter-canvas-edge, .otter-canvas-edge--active")!;
    const selected = edge.classList.contains("otter-canvas-edge--active");
    const marker = selected ? "otter-canvas-arrow-active" : "otter-canvas-arrow";
    const curves = edge.getAttribute("d")!.split(/(?=M)/);
    const arrow = group.querySelector(".otter-canvas-arrow, .otter-canvas-arrow--active");
    const triangles = arrow?.getAttribute("d")!.split(/(?=M)/);
    if (!curves.length || curves.length > 32) throw Error("Empty or unbounded wire batch");
    if (curves.length === 1) {
      if (arrow || edge.getAttribute("marker-end") !== `url(#${marker})`) throw Error("Missing or duplicate marker");
    } else if (triangles?.length !== curves.length || edge.hasAttribute("marker-end") ||
        arrow!.classList.contains("otter-canvas-arrow--active") !== selected || group.children.length !== 2) {
      throw Error("Missing, duplicate or miscolored batch arrows");
    }
    if (expected) {
      const width = parseFloat(getComputedStyle(edge).strokeWidth);
      if (width !== (selected ? 3.1 : 2.35)) throw Error("Wire thickness changed");
      if (arrow && getComputedStyle(arrow).stroke !== "none") throw Error("Batch arrows inherited a wire outline");
      for (let i = 0; i < curves.length; i++) {
        const wire = expected[total + i];
        if (!wire || wire.active !== selected || (triangles ? !sameCurve(curves[i], wire.d) : wire.d !== curves[i])) {
          throw Error(`Wrong wire at ${total + i}`);
        }
        if (triangles) checkArrow(triangles[i], wire, width);
      }
    }
    total += curves.length;
    if (selected) active += curves.length;
  }
  if (expected && total !== expected.length) throw Error(`Expected ${expected.length} wires; got ${total}`);
  return { total, active };
}

function sameCurve(path: string, reference: string) {
  const match = /^M(\S+) (\S+)C(\S+) (\S+) (\S+) (\S+) (\S+) (\S+)$/.exec(path);
  const expected = reference.split(/[MC, ]+/).filter(Boolean).map(Number);
  return match && expected.length === 8 && expected.every((v, i) => Math.abs(v - Number(match[i + 1])) <= .000051);
}

function checkArrow(path: string, wire: OtterCanvasProjectedWire, width: number) {
  // In marker coordinates the vertices are (9, 3.5), (0, .4), (0, 6.6),
  // relative to refX=7.8, refY=3.5. The terminal tangent is always horizontal.
  const match = /^M(\S+) (\S+)l(\S+) (\S+)v(\S+)Z$/.exec(path);
  if (!match) throw Error(`Invalid arrow on ${wire.id}`);
  const [x, y, dx, dy, height] = match.slice(1).map(Number);
  const mx = (px: number) => (px - wire.target.x) / width + 7.8;
  const my = (py: number) => (py - wire.target.y) / width + 3.5;
  const points = [mx(x), my(y), mx(x + dx), my(y + dy), my(y + dy + height)];
  if (![9, 3.5, 0, .4, 6.6].every((v, i) => Math.abs(points[i] - v) < .0001)) {
    throw Error(`Arrow no longer matches its marker on ${wire.id}`);
  }
}
