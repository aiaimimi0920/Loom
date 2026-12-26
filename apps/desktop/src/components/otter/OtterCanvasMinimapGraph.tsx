// The view rectangle follows the camera independently of these world-space shapes.
import { memo, useState } from "react";
import { minimapFrame, type MapBox, type MapLine, type MinimapInput } from "../../services/otterCanvas/minimapFrame.ts";
import { sameHighlight, sameMinimapGraph } from "./otterCanvasRendering.ts";
import type { MinimapProjection } from "./useOtterCanvasViewport.ts";

type ToMap = MinimapProjection["toMap"];
interface MinimapGraphProps extends MinimapInput {
  toMap: ToMap;
  mapScale: number;
}

export const MinimapGraph = memo(function MinimapGraph(props: MinimapGraphProps) {
  const { toMap, mapScale } = props;
  const [frame, setFrame] = useState(() => minimapFrame(props));
  const { input, links, boxes } = frame;
  if (input.snapshot !== props.snapshot || input.highlighted !== props.highlighted || input.selectedNodeId !== props.selectedNodeId) {
    setFrame(minimapFrame(props, frame));
    return null;
  }
  return (
    <>
      {links.map((lines, i) => <Lines key={i} lines={lines} toMap={toMap} />)}
      <defs>
        <marker id="otter-canvas-minimap-arrow" markerWidth="6" markerHeight="5" refX="5" refY="2.5" orient="auto">
          <polygon points="0 0, 6 2.5, 0 5" className="otter-canvas-minimap__arrow" />
        </marker>
      </defs>
      {boxes.map((nodes, i) => <Boxes key={i} nodes={nodes} toMap={toMap} mapScale={mapScale} />)}
    </>
  );
}, (a, b) => a.toMap === b.toMap && a.mapScale === b.mapScale && sameHighlight(a, b) &&
  sameMinimapGraph(a.snapshot, b.snapshot));

const Lines = memo(function Lines({ lines, toMap }: { lines: (MapLine | null)[]; toMap: ToMap }) {
  return lines.map(line => {
    if (!line) return null;
    const source = toMap(line.x1, line.y1);
    const target = toMap(line.x2, line.y2);
    return (
      <line
        key={line.id}
        className={line.active ? "otter-canvas-minimap__edge otter-canvas-minimap__edge--active" : "otter-canvas-minimap__edge"}
        x1={source.x}
        y1={source.y}
        x2={target.x}
        y2={target.y}
        markerEnd="url(#otter-canvas-minimap-arrow)"
      />
    );
  });
});

const Boxes = memo(function Boxes({ nodes, toMap, mapScale }: { nodes: MapBox[]; toMap: ToMap; mapScale: number }) {
  return nodes.map(node => {
    const point = toMap(node.x, node.y);
    return (
      <rect
        key={node.id}
        className="otter-canvas-minimap__node"
        x={point.x}
        y={point.y}
        width={Math.max(2, node.width * mapScale)}
        height={Math.max(2, node.height * mapScale)}
      />
    );
  });
});
