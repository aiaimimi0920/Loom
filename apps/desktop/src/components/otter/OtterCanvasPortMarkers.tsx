// Batch disjoint badges and sockets only in dense, unlabelled overviews.
import { memo, useLayoutEffect, useRef } from "react";
import type { OverlayPort } from "../../services/otterCanvas/ports.ts";
import { columnText, svgCoordinate } from "./otterCanvasPathData";

interface Run {
  ports: OverlayPort[];
  left: number;
  right: number;
  top: number;
  bottom: number;
}

const BLOCK = 64;

export function portRuns(ports: OverlayPort[]) {
  if (ports.length < 512) return null;
  const runs: Run[] = [];
  let block = 0;
  for (let i = 0; i < ports.length; i++) {
    if (i % BLOCK === 0) block = runs.length;
    const port = ports[i];
    const left = Math.min(port.badgeX, port.wireTip.x), right = Math.max(port.badgeX, port.wireTip.x);
    const top = port.socketCy - port.shape.height / 2, bottom = port.socketCy + port.shape.height / 2;
    let run: Run | undefined;
    // Inputs and outputs usually alternate. Only skip the intervening run
    // when even the stroked bounds (including antialiasing) cannot touch.
    for (let j = runs.length - 1; j >= block && j >= runs.length - 2; j--) {
      const candidate = runs[j], first = candidate.ports[0];
      if (left <= candidate.right + 3 && right >= candidate.left - 3 &&
          top <= candidate.bottom + 3 && bottom >= candidate.top - 3) break;
      if (first.shape === port.shape && first.state === port.state &&
          first.portId === port.portId && first.label === port.label) {
        run = candidate;
        break;
      }
    }
    if (run) {
      run.ports.push(port);
      run.left = Math.min(run.left, left);
      run.right = Math.max(run.right, right);
      run.top = Math.min(run.top, top);
      run.bottom = Math.max(run.bottom, bottom);
    } else {
      // Crowded or heterogeneous rails are cheaper as individual transforms.
      if (runs.length >= ports.length / 4) return null;
      runs.push({ ports: [port], left, right, top, bottom });
    }
  }
  return runs;
}

// A selection can replace every port without moving it. Each run shares one
// shape, so its two paths depend only on that shape and the ordered anchors.
function sameGeometry(ports: OverlayPort[], old: OverlayPort[]) {
  return old.length === ports.length &&
    ports.every((p, j) => p === old[j] || (p.badgeX === old[j].badgeX && p.socketCy === old[j].socketCy));
}

function sameColumns(ports: OverlayPort[], old: OverlayPort[]) {
  return old.length === ports.length && ports.every((port, j) => port.badgeX === old[j].badgeX);
}

function aligned(ports: OverlayPort[]) {
  const y = ports[0].socketCy;
  return ports.every(port => port.socketCy === y);
}

export function OtterCanvasPortMarkers({ runs }: { runs: Run[] }) {
  const layer = useRef<SVGGElement>(null);
  const previous = useRef<Run[]>([]);
  useLayoutEffect(() => {
    let group = layer.current!.firstElementChild;
    let columns: Map<number, string> | undefined;
    // At most one row per badge shape, only for this commit. Matching columns
    // share the same local paths regardless of the row's vertical position.
    let rows: Map<OverlayPort["shape"], { ports: OverlayPort[]; badges: string; sockets: string }> | undefined;
    for (let i = 0; group && i < runs.length; i++, group = group.nextElementSibling) {
      const { ports } = runs[i], old = previous.current[i]?.ports;
      const first = ports[0];
      const retained = old && old[0].key === first.key && old[0].shape === first.shape;
      if (retained && sameGeometry(ports, old)) continue;
      const { height, outline } = first.shape;
      let badges = "", sockets = "";
      const row = first.socketCy;
      // A single shifted or clamped anchor must put the whole run back on
      // the general path. Zero-length subpaths with round caps are sockets.
      if (ports.length === 1) {
        group.setAttribute("transform", `translate(${first.badgeX} ${row})`);
        if (retained && old.length === 1) continue;
        badges = `M0 ${-height / 2}${outline}`;
        sockets = `M${first.shape.socketCx} 0h0`;
      } else if (aligned(ports)) {
        const wasRow = retained && old.length > 1 && aligned(old);
        if (!wasRow || old[0].socketCy !== row) group.setAttribute("transform", `translate(0 ${row})`);
        if (wasRow && sameColumns(ports, old)) continue;
        rows ??= new Map();
        const cached = rows.get(first.shape);
        if (cached && sameColumns(ports, cached.ports)) {
          badges = cached.badges;
          sockets = cached.sockets;
        } else {
          columns ??= new Map();
          const badgeTail = ` ${-height / 2}${outline}`;
          for (const port of ports) {
            badges += `M${columnText(port.badgeX, columns)}${badgeTail}`;
            sockets += `M${columnText(port.socketCx, columns)} 0h0`;
          }
          rows.set(first.shape, { ports, badges, sockets });
        }
      } else {
        group.removeAttribute("transform");
        for (const port of ports) {
          badges += `M${svgCoordinate(port.badgeX)} ${svgCoordinate(port.socketCy - height / 2)}${outline}`;
          sockets += `M${svgCoordinate(port.socketCx)} ${svgCoordinate(port.socketCy)}h0`;
        }
      }
      group.lastElementChild!.previousElementSibling!.setAttribute("d", badges);
      group.lastElementChild!.setAttribute("d", sockets);
    }
    previous.current = runs;
  }, [runs]);
  return <g ref={layer} data-batches="true"><PortGroups runs={runs} /></g>;
}

const PortGroups = memo(function PortGroups({ runs }: { runs: Run[] }) {
  return runs.map(({ ports }) => {
    const first = ports[0];
    return (
      <g key={first.key} className={`otter-canvas-port otter-canvas-port--${first.side} otter-canvas-port--${first.state}`}
        data-port-id={first.portId} data-port-side={first.side}>
        <title>{first.label}</title>
        <path className="otter-canvas-port__badge" />
        <path className="otter-canvas-port__socket" strokeWidth={2 * first.socketRadius} strokeLinecap="round" />
      </g>
    );
  });
}, (a, b) => a.runs.length === b.runs.length && a.runs.every(({ ports }, i) => {
  const p = ports[0], q = b.runs[i].ports[0];
  return p.key === q.key && p.side === q.side && p.state === q.state && p.label === q.label &&
    p.portId === q.portId && p.socketRadius === q.socketRadius;
}));
