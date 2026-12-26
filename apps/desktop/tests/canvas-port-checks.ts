import type { OtterCanvasProjectedPort } from "../src/services/otterCanvas/types";

// Disjoint shapes may trade places. Match each socket to one original port,
// then reconstruct the badge's absolute polygon independently of the renderer.
export function checkPortBatches(host: Element, expected?: OtterCanvasProjectedPort[]) {
  const byPosition = new Map<string, number[]>();
  const key = (x: number, y: number, side: string, id: string, label: string, state: string) =>
    JSON.stringify([Math.round(x * 1e4), Math.round(y * 1e4), side, id, label, state]);
  const paintOrder: number[] = [];
  for (const [i, port] of (expected ?? []).entries()) {
    const id = key(port.socketCx, port.socketCy, port.side, port.portId, port.label, port.state);
    const entries = byPosition.get(id);
    if (entries) entries.push(i);
    else byPosition.set(id, [i]);
  }
  let total = 0, active = 0;
  const groups = host.querySelectorAll<SVGGElement>("[data-batches] > .otter-canvas-port");
  if (!groups.length) throw Error("Missing port batches");
  for (const [order, group] of groups.entries()) {
    const state = ["active", "idle", "connected"].find(s => group.classList.contains(`otter-canvas-port--${s}`));
    const side = group.getAttribute("data-port-side")!;
    const id = group.getAttribute("data-port-id")!;
    const label = group.querySelector("title")!.textContent!;
    const badge = group.querySelector(".otter-canvas-port__badge")!;
    const socket = group.querySelector(".otter-canvas-port__socket")!;
    const outlines = badge.getAttribute("d")!.split(/(?=M)/);
    const points = socket.getAttribute("d")!.split(/(?=M)/);
    const transform = group.getAttribute("transform");
    const translation = transform && /^translate\((\S+) (\S+)\)$/.exec(transform);
    if (transform && !translation) throw Error(`Invalid port translation: ${transform}`);
    const dx = translation ? +translation[1] : 0, dy = translation ? +translation[2] : 0;
    const style = getComputedStyle(socket);
    if (!state || outlines.length !== points.length || points.length > 64 || !points.length ||
        style.strokeLinecap !== "round" || style.stroke === "none" || getComputedStyle(badge).filter !== "none") {
      throw Error("Incomplete, unbounded or unpainted port batch");
    }
    if (expected) points.forEach((point, i) => {
      const center = /^M(\S+) (\S+)h0$/.exec(point);
      if (!center) throw Error(`Invalid socket: ${point}`);
      const index = key(dx + Number(center[1]), dy + Number(center[2]), side, id, label, state);
      const slot = byPosition.get(index)?.shift();
      if (slot === undefined || Math.abs(parseFloat(style.strokeWidth) / 2 - expected[slot].socketRadius) > .0001) {
        throw Error(`Mismatched port: ${index}`);
      }
      paintOrder[slot] = order;
      checkBadge(outlines[i], expected[slot], dx, dy);
    });
    total += points.length;
    if (state === "active") active += points.length;
  }
  if (expected && expected.length !== total) throw Error(`Expected ${expected.length} ports; got ${total}`);
  if (expected) checkPaintOrder(expected, paintOrder);
  return { total, active, groups: groups.length };
}

function checkPaintOrder(ports: OtterCanvasProjectedPort[], order: number[]) {
  const bounds = ports.map(({ pathD, wireTip }) => {
    const [, x, y] = pathD.split(" ");
    return { left: Math.min(+x, wireTip.x), right: Math.max(+x, wireTip.x), top: +y, bottom: 2 * wireTip.y - +y };
  });
  for (let i = 0; i < ports.length; i++) {
    const a = bounds[i];
    for (let j = i + 1; j < ports.length && j < i + 64; j++) {
      const b = bounds[j];
      if (order[i] >= order[j] && a.left <= b.right + 1.25 && a.right + 1.25 >= b.left &&
          a.top <= b.bottom + 1.25 && a.bottom + 1.25 >= b.top) throw Error(`Overlapping badges reordered: ${i}, ${j}`);
    }
  }
}

function checkBadge(outline: string, port: OtterCanvasProjectedPort, offsetX: number, offsetY: number) {
  const match = /^M(\S+) (\S+)h(\S+)l(\S+) (\S+)l(\S+) (\S+)h(\S+)Z$/.exec(outline);
  if (!match) throw Error(`Invalid badge: ${outline}`);
  const [x, y, w, dx, dy, back, down, close] = match.slice(1).map(Number);
  const points = [x, y, x + w, y, x + w + dx, y + dy, x + w + dx + back, y + dy + down, x + w + dx + back + close, y + dy + down];
  const expected = port.pathD.split(" ").filter(token => !["M", "L", "Z"].includes(token)).map(Number);
  if (!points.every((v, i) => Math.abs(v + (i % 2 ? offsetY : offsetX) - expected[i]) < .0001)) {
    throw Error(`Misaligned badge: ${port.key}`);
  }
}
