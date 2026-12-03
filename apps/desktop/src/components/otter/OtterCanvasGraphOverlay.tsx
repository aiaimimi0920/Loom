// Renders Otter-style directional node ports and glowing Bezier link wires above canvas nodes.

import { useMemo } from "react";

import {
  projectCanvasPortOverlays,
  type OtterCanvasEdge,
  type OtterCanvasLayout,
} from "../../services/otterCanvas.ts";

interface OtterCanvasGraphOverlayProps {
  layout: OtterCanvasLayout;
  edges: OtterCanvasEdge[];
  surfaceWidth: number;
  surfaceHeight: number;
  selectedNodeId: string | null;
  highlighted: Set<string>;
}

export function OtterCanvasGraphOverlay({
  layout,
  edges,
  surfaceWidth,
  surfaceHeight,
  selectedNodeId,
  highlighted,
}: OtterCanvasGraphOverlayProps) {
  const { ports, wires } = useMemo(
    () => projectCanvasPortOverlays(layout, edges, highlighted, selectedNodeId !== null),
    [edges, highlighted, layout, selectedNodeId],
  );

  return (
    <svg
      className="otter-canvas-edges"
      viewBox={`0 0 ${surfaceWidth} ${surfaceHeight}`}
      role="presentation"
    >
      <defs>
        <marker
          id="otter-canvas-arrow"
          markerWidth="9"
          markerHeight="7"
          refX="7.8"
          refY="3.5"
          orient="auto"
        >
          <polygon points="0 0.4, 9 3.5, 0 6.6" className="otter-canvas-arrow" />
        </marker>
        <marker
          id="otter-canvas-arrow-active"
          markerWidth="9"
          markerHeight="7"
          refX="7.8"
          refY="3.5"
          orient="auto"
        >
          <polygon points="0 0.4, 9 3.5, 0 6.6" className="otter-canvas-arrow--active" />
        </marker>
      </defs>

      {wires.map((wire) => (
        <g key={wire.id} className="otter-canvas-wire-group">
          <path
            className={
              wire.active
                ? "otter-canvas-edge-halo otter-canvas-edge-halo--active"
                : "otter-canvas-edge-halo"
            }
            d={wire.d}
            fill="none"
          />
          <path
            className={wire.active ? "otter-canvas-edge--active" : "otter-canvas-edge"}
            d={wire.d}
            fill="none"
            markerEnd={wire.active ? "url(#otter-canvas-arrow-active)" : "url(#otter-canvas-arrow)"}
          />
          <path
            className={
              wire.active
                ? "otter-canvas-edge-flow otter-canvas-edge-flow--active"
                : "otter-canvas-edge-flow"
            }
            d={wire.d}
            fill="none"
          />
        </g>
      ))}

      {ports.map((port) => (
        <g
          key={port.key}
          className={`otter-canvas-port otter-canvas-port--${port.side} otter-canvas-port--${port.state}`}
          data-port-id={port.portId}
          data-port-side={port.side}
        >
          <title>{port.label}</title>
          <path className="otter-canvas-port__badge" d={port.pathD} />
          <circle
            className="otter-canvas-port__socket"
            cx={port.socketCx}
            cy={port.socketCy}
            r={port.socketRadius}
          />
          {port.showLabel ? (
            <text
              className="otter-canvas-port__label"
              x={port.labelX}
              y={port.labelY}
              textAnchor={port.side === "input" ? "end" : "start"}
              dominantBaseline="central"
            >
              {port.label}
            </text>
          ) : null}
        </g>
      ))}
    </svg>
  );
}
