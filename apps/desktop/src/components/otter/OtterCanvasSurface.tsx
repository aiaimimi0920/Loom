// Renders the full-bleed projected node graph, floating zoom HUD, and optional minimap.

import {
  useMemo,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type RefObject,
  type WheelEvent,
} from "react";
import { Button } from "@neuro/ui";

import type { OtterCanvasLayout, OtterCanvasSnapshot, OtterCanvasViewport } from "../../services/otterCanvas.ts";
import { OVERLAY_OVERVIEW_SCALE, sceneWindow, type SceneWindow } from "../../services/otterCanvas/sceneWindow.ts";
import { useUiText } from "../../i18n/index.ts";
import { OtterCanvasGraphOverlay } from "./OtterCanvasGraphOverlay.tsx";
import { DENSE_NODE_COUNT, OtterCanvasNodeLayer } from "./OtterCanvasNode.tsx";
import { MinimapGraph } from "./OtterCanvasMinimapGraph.tsx";
import {
  MINIMAP_HEIGHT,
  MINIMAP_WIDTH,
  type MinimapProjection,
} from "./useOtterCanvasViewport.ts";

interface OtterCanvasSurfaceProps {
  snapshot: OtterCanvasSnapshot;
  layout: OtterCanvasLayout;
  sceneTransform: string;
  baseUrl: string;
  surfaceWidth: number;
  surfaceHeight: number;
  viewport: OtterCanvasViewport;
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

function useSceneWindow(enabled: boolean, x: number, y: number, width: number, height: number, overlayScale?: number) {
  const [previous, setPrevious] = useState<SceneWindow | null>(null);
  const clip = enabled ? sceneWindow(previous, x, y, width, height, overlayScale) : null;
  if (clip !== previous) setPrevious(clip);
  return clip;
}

export function OtterCanvasSurface({
  snapshot,
  layout,
  sceneTransform,
  baseUrl,
  surfaceWidth,
  surfaceHeight,
  viewport: { scale, offsetX, offsetY },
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
  // Tab focus can natively scroll an overflow:hidden surface independently of the camera.
  const [scrolled, setScrolled] = useState(false);
  const large = layout.nodes.length > 256 || snapshot.edges.length > 512;
  const hasPreviews = useMemo(() => large && snapshot.nodes.some(node => node.previewAvailable), [large, snapshot]);
  const x = (offsetX - layout.worldOriginX) * scale, y = (offsetY - layout.worldOriginY) * scale;
  const windowed = !scrolled && large;
  const clip = useSceneWindow(windowed, x, y, surfaceWidth, surfaceHeight, scale);
  // The wide window determines density, not whether detail can reuse its zoom bounds.
  const overviewClip = useSceneWindow(windowed && scale < OVERLAY_OVERVIEW_SCALE, x, y, surfaceWidth, surfaceHeight);
  // Preview lifetimes must not follow the shorter SVG zoom window.
  const previewClip = useSceneWindow(!scrolled && hasPreviews, x, y, surfaceWidth, surfaceHeight);
  const nodeClip = previewClip ?? (layout.nodes.length >= DENSE_NODE_COUNT ? clip : null);
  // Within the overscan margin a pan only changes the parent transform.
  const scene = useMemo(() => (
    <>
      <OtterCanvasGraphOverlay
        layout={layout}
        clip={clip}
        overviewClip={overviewClip}
        edges={snapshot.edges}
        surfaceWidth={surfaceWidth}
        surfaceHeight={surfaceHeight}
        selectedNodeId={selectedNodeId}
        highlighted={highlighted}
      />
      <OtterCanvasNodeLayer
        snapshot={snapshot}
        layout={layout}
        clip={nodeClip}
        large={large}
        surfaceWidth={surfaceWidth}
        surfaceHeight={surfaceHeight}
        selectedNodeId={selectedNodeId}
        highlighted={highlighted}
        baseUrl={baseUrl}
        hasNodes={hasNodes}
        onSelect={onSelect}
      />
    </>
  ), [layout, clip, overviewClip, snapshot, nodeClip, large, surfaceWidth, surfaceHeight,
    selectedNodeId, highlighted, baseUrl, hasNodes, onSelect]);

  return (
    <div
      ref={surfaceRef}
      onScroll={({ currentTarget }) => setScrolled(currentTarget.scrollLeft !== 0 || currentTarget.scrollTop !== 0)}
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
      <div className="otter-canvas-scene" style={{ transform: sceneTransform }}>{scene}</div>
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
            <MinimapGraph
              snapshot={snapshot}
              toMap={minimap.toMap}
              mapScale={minimap.scale}
              selectedNodeId={selectedNodeId}
              highlighted={highlighted}
            />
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
