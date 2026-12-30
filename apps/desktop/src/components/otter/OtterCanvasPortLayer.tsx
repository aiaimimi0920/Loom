// Individual ports: React owns structure and paint, the committed frame owns geometry.
import { memo, useId, useLayoutEffect, useRef, useState } from "react";

import { absoluteBadgePath, type OverlayPort } from "../../services/otterCanvas/ports.ts";
import type { SceneWindow } from "../../services/otterCanvas/sceneWindow.ts";
import { portGlows } from "./OtterCanvasPortGlow";

interface PortFrame {
  ports: OverlayPort[];
  overview: boolean;
  clip: SceneWindow | null;
  scale: number;
}

// Long labels may face into the viewport even when their badges are distant.
function labelOnly(port: OverlayPort, clip: SceneWindow | null) {
  return port.showLabel && !!clip && (port.socketCx < clip.left || port.socketCx > clip.right);
}

function updateDetail(group: Element, port: OverlayPort, old: OverlayPort | undefined, onlyLabel: boolean) {
  if (!onlyLabel) {
    // The title precedes the badge and socket, with an optional label last.
    const badge = group.firstElementChild!.nextElementSibling!;
    const socket = badge.nextElementSibling!;
    if (old?.shape !== port.shape || old.badgeX !== port.badgeX || old.socketCy !== port.socketCy) {
      badge.setAttribute("d", absoluteBadgePath(port));
    }
    if (old?.socketCx !== port.socketCx) socket.setAttribute("cx", String(port.socketCx));
    if (old?.socketCy !== port.socketCy) socket.setAttribute("cy", String(port.socketCy));
    if (old?.socketRadius !== port.socketRadius) socket.setAttribute("r", String(port.socketRadius));
  }
  if (port.showLabel) {
    const label = group.lastElementChild!;
    if (!old?.showLabel || old.labelX !== port.labelX) label.setAttribute("x", String(port.labelX));
    if (!old?.showLabel || old.labelY !== port.labelY) label.setAttribute("y", String(port.labelY));
  }
}

function positionPorts(layer: SVGSVGElement, frame: PortFrame, last: PortFrame | null) {
  const { ports, overview, scale, clip } = frame;
  let group = layer.firstElementChild!;
  for (let i = 0; i < ports.length; i++, group = group.nextElementSibling!) {
    const port = ports[i], prior = last?.ports[i];
    // A reorder or mode switch invalidates the previous DOM-slot association.
    const old = last?.overview === overview && prior?.key === port.key ? prior : undefined;
    if (!overview) {
      if (last?.overview) (group as SVGGElement).style.transform = "";
      if (port === old && clip === last?.clip) continue;
      const onlyLabel = labelOnly(port, clip);
      const retained = old && labelOnly(old, last!.clip) === onlyLabel ? old : undefined;
      updateDetail(group, port, retained, onlyLabel);
      continue;
    }
    // Compare normalized anchors at float precision. Clamped rails can move
    // on zoom even with unchanged node data.
    const x = Math.fround(port.badgeX / scale), y = Math.fround(port.socketCy / scale);
    if (old && Math.fround(old.badgeX / last!.scale) === x && Math.fround(old.socketCy / last!.scale) === y) continue;
    (group as SVGGElement).style.transform = `translate(${x}%, ${y}%)`;
  }
}

export function OtterCanvasPortLayer({ large, ...frame }: PortFrame & { large: boolean }) {
  const { ports, overview, scale, clip } = frame;
  const layer = useRef<SVGSVGElement>(null);
  const prefix = useId();
  const [imageFailed, setImageFailed] = useState(false);
  const glows = large && !overview && !imageFailed
    ? portGlows(ports, prefix, () => setImageFailed(true)) : null;
  const previous = useRef<PortFrame | null>(null);
  useLayoutEffect(() => {
    positionPorts(layer.current!, frame, previous.current);
    previous.current = frame;
  });
  // With no viewBox only overview translations scale, not the badges.
  const extent = overview ? 100 * scale : "100%";
  return (
    <svg ref={layer} width={extent} height={extent} overflow="visible">
      <PortGroups ports={ports} overview={overview} clip={clip} markers={glows?.markers} />
      {glows && <defs>{glows.definitions}</defs>}
    </svg>
  );
}

type PortGroupProps = Omit<PortFrame, "scale"> & { markers?: Map<OverlayPort["shape"], string> };

function marker(port: OverlayPort, props: PortGroupProps) {
  return port.state === "connected" ? props.markers?.get(port.shape) : undefined;
}

const PortGroups = memo(function PortGroups(props: PortGroupProps) {
  return props.ports.map(port => <Port key={port.key} port={port} overview={props.overview}
    marker={marker(port, props)} labelOnly={labelOnly(port, props.clip)} />);
}, (a, b) => a.overview === b.overview && a.ports.length === b.ports.length && a.ports.every((p, i) => {
  const q = b.ports[i];
  return p.key === q.key && p.portId === q.portId && p.side === q.side && p.label === q.label &&
    p.state === q.state && p.showLabel === q.showLabel && labelOnly(p, a.clip) === labelOnly(q, b.clip) &&
    (a.overview ? p.shape === q.shape : marker(p, a) === marker(q, b));
}));

const Port = memo(function Port({ port, overview, labelOnly, marker }: {
  port: OverlayPort; overview: boolean; labelOnly: boolean; marker?: string;
}) {
  const shape = overview ? port.shape : undefined;
  return (
    <g
      className={`otter-canvas-port otter-canvas-port--${port.side} otter-canvas-port--${port.state}`}
      data-port-id={port.portId}
      data-port-side={port.side}
    >
      <title>{port.label}</title>
      {!labelOnly && <>
        <path className="otter-canvas-port__badge" markerStart={marker} d={shape?.pathD} />
        <circle className="otter-canvas-port__socket" cx={shape?.socketCx}
          cy={overview ? 0 : undefined} r={shape?.socketRadius} />
      </>}
      {port.showLabel ? (
        <text
          className="otter-canvas-port__label"
          textAnchor={port.side === "input" ? "end" : "start"}
          dominantBaseline="central"
        >
          {port.label}
        </text>
      ) : null}
    </g>
  );
});
