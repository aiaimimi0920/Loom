// Renders the full-bleed projected node graph, floating zoom HUD, and optional minimap.

import type {
  KeyboardEvent,
  PointerEvent,
  RefObject,
  WheelEvent,
} from "react";
import { Button } from "@neuro/ui";

import {
  edgeWorldEndpoints,
  isEdgeHighlighted,
  type OtterCanvasLayout,
  type OtterCanvasSnapshot,
} from "../../services/otterCanvas.ts";
import { useUiText } from "../../i18n/index.ts";
import { OtterCanvasGraphOverlay } from "./OtterCanvasGraphOverlay.tsx";
import { OtterCanvasNode } from "./OtterCanvasNode.tsx";
import {
  MINIMAP_HEIGHT,
  MINIMAP_WIDTH,
  type MinimapProjection,
} from "./useOtterCanvasViewport.ts";

interface OtterCanvasSurfaceProps {
  snapshot: OtterCanvasSnapshot;
  layout: OtterCanvasLayout;
  baseUrl: string;
  surfaceWidth: number;
  surfaceHeight: number;
  scale: number;
  hasNodes: boolean;
  isPanning: boolean;
  selectedNodeId: string | null;
  highlighted: Set<string>;
  showMinimap: boolean;
  minimap: MinimapProjection;
  surfaceRef: RefObject<HTMLDivElement | null>;
  minimapRef: RefObject<HTMLDivElement | null>;
  onWheel: (event: WheelEvent<HTMLDivElement>) => void;
  onPointerDown: (event: PointerEvent<HTMLDivElement>) => void;
  onMinimapPointerDown: (event: PointerEvent<HTMLDivElement>) => void;
  onKeyDown: (event: KeyboardEvent<HTMLDivElement>) => void;
  onSelect: (nodeId: string) => void;
  onZoomIn: () => void;
  onZoomOut: () => void;
  onResetZoom: () => void;
  onToggleMinimap: () => void;
}

export function OtterCanvasSurface({
  snapshot,
  layout,
  baseUrl,
  surfaceWidth,
  surfaceHeight,
  scale,
  hasNodes,
  isPanning,
  selectedNodeId,
  highlighted,
  showMinimap,
  minimap,
  surfaceRef,
  minimapRef,
  onWheel,
  onPointerDown,
  onMinimapPointerDown,
  onKeyDown,
  onSelect,
  onZoomIn,
  onZoomOut,
  onResetZoom,
  onToggleMinimap,
}: OtterCanvasSurfaceProps) {
  const { t } = useUiText();
  return (
    <div
      ref={surfaceRef}
      className={`otter-canvas-surface${hasNodes ? " otter-canvas-surface--interactive" : ""}${isPanning ? " otter-canvas-surface--panning" : ""}`}
      onWheel={onWheel}
      onPointerDown={onPointerDown}
      onKeyDown={onKeyDown}
      role="region"
      aria-label={t("otter.surface.ariaLabel")}
      aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown Home + -"
      tabIndex={hasNodes ? 0 : undefined}
    >
      <div className="otter-canvas-grid" aria-hidden="true" />
      <OtterCanvasGraphOverlay
        layout={layout}
        edges={snapshot.edges}
        surfaceWidth={surfaceWidth}
        surfaceHeight={surfaceHeight}
        selectedNodeId={selectedNodeId}
        highlighted={highlighted}
      />
      <div className="otter-canvas-node-layer">
        {layout.nodes.map((node) => (
          <OtterCanvasNode
            key={node.id}
            node={node}
            baseUrl={baseUrl}
            viewportWidth={surfaceWidth}
            viewportHeight={surfaceHeight}
            selected={selectedNodeId !== null && highlighted.has(node.id)}
            interactive={hasNodes}
            onSelect={onSelect}
          />
        ))}
      </div>
      {!hasNodes ? (
        <div className="otter-canvas-placeholder" aria-live="polite">
          {t("otter.canvas.empty")}
        </div>
      ) : null}
      {hasNodes && showMinimap ? (
        <div
          ref={minimapRef}
          className="otter-canvas-minimap"
          style={{ width: "168px", height: "109px" }}
          onPointerDown={onMinimapPointerDown}
          role="presentation"
        >
          <svg viewBox={`0 0 ${MINIMAP_WIDTH} ${MINIMAP_HEIGHT}`} width="100%" height="100%">
            {snapshot.edges.map((edge) => {
              const endpoints = edgeWorldEndpoints(snapshot, edge);
              if (!endpoints) return null;
              const active = selectedNodeId !== null && isEdgeHighlighted(edge, highlighted);
              const source = minimap.toMap(endpoints.source.x, endpoints.source.y);
              const target = minimap.toMap(endpoints.target.x, endpoints.target.y);
              return (
                <line
                  key={edge.id}
                  className={
                    active
                      ? "otter-canvas-minimap__edge otter-canvas-minimap__edge--active"
                      : "otter-canvas-minimap__edge"
                  }
                  x1={source.x}
                  y1={source.y}
                  x2={target.x}
                  y2={target.y}
                  markerEnd="url(#otter-canvas-minimap-arrow)"
                />
              );
            })}
            <defs>
              <marker id="otter-canvas-minimap-arrow" markerWidth="6" markerHeight="5" refX="5" refY="2.5" orient="auto">
                <polygon points="0 0, 6 2.5, 0 5" className="otter-canvas-minimap__arrow" />
              </marker>
            </defs>
            {snapshot.nodes.map((node) => {
              const point = minimap.toMap(node.x, node.y);
              return (
                <rect
                  key={node.id}
                  className="otter-canvas-minimap__node"
                  x={point.x}
                  y={point.y}
                  width={Math.max(2, node.width * minimap.scale)}
                  height={Math.max(2, node.height * minimap.scale)}
                />
              );
            })}
            <rect
              className="otter-canvas-minimap__view"
              x={minimap.viewRect.x}
              y={minimap.viewRect.y}
              width={minimap.viewRect.w}
              height={minimap.viewRect.h}
            />
          </svg>
        </div>
      ) : null}
      {hasNodes ? (
        <div
          className="otter-canvas-hud"
          onPointerDown={(event) => event.stopPropagation()}
        >
          <Button
            compact
            variant="quiet"
            onClick={onZoomOut}
            aria-label={t("otter.toolbar.zoomOut")}
            title={t("otter.toolbar.zoomOut")}
          >
            -
          </Button>
          <Button
            compact
            variant="quiet"
            className="otter-canvas-zoom__value"
            onClick={onResetZoom}
            title={t("otter.toolbar.resetZoom")}
          >
            {Math.round(scale * 100)}%
          </Button>
          <Button
            compact
            variant="quiet"
            onClick={onZoomIn}
            aria-label={t("otter.toolbar.zoomIn")}
            title={t("otter.toolbar.zoomIn")}
          >
            +
          </Button>
          <span className="otter-canvas-hud__divider" aria-hidden="true" />
          <Button
            compact
            variant="quiet"
            onClick={onToggleMinimap}
            aria-pressed={showMinimap}
          >
            {t("otter.toolbar.minimap")}
          </Button>
        </div>
      ) : null}
    </div>
  );
}
