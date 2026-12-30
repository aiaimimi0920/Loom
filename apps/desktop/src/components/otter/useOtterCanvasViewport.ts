// Owns responsive Otter canvas viewport projection and pointer/keyboard interaction lifetimes.

import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  type WheelEvent as ReactWheelEvent,
} from "react";

import {
  fitViewport,
  viewportLayout,
  type OtterCanvasLayout,
  type OtterCanvasSnapshot,
  type OtterCanvasViewport,
} from "../../services/otterCanvas.ts";

export const SURFACE_WIDTH = 1000;
export const SURFACE_HEIGHT = 620;
export const MIN_SCALE = 0.05;
export const MAX_SCALE = 6;
export const MINIMAP_WIDTH = 200;
export const MINIMAP_HEIGHT = 130;

const ZOOM_STEP = 1.15;
const MINIMAP_PADDING = 8;
const MINIMAP_WORLD_EXPANSION = 1.8;
const DRAG_THRESHOLD = 3;
const KEYBOARD_PAN_PIXELS = 48;

export interface MinimapProjection {
  scale: number;
  originX: number;
  originY: number;
  worldX: number;
  worldY: number;
  toMap: (worldX: number, worldY: number) => { x: number; y: number };
  viewRect: { x: number; y: number; w: number; h: number };
}

interface SurfaceDrag {
  pointerId: number;
  startClientX: number;
  startClientY: number;
  origin: OtterCanvasViewport;
  rectWidth: number;
  rectHeight: number;
  surfaceWidth: number;
  surfaceHeight: number;
}

function minimapTransform(bounds: OtterCanvasSnapshot["bounds"]) {
  const nodeWidth = bounds.width > 0 ? bounds.width : 1;
  const nodeHeight = bounds.height > 0 ? bounds.height : 1;
  const worldWidth = nodeWidth * MINIMAP_WORLD_EXPANSION;
  const worldHeight = nodeHeight * MINIMAP_WORLD_EXPANSION;
  const worldX = bounds.x + nodeWidth / 2 - worldWidth / 2;
  const worldY = bounds.y + nodeHeight / 2 - worldHeight / 2;
  const usableWidth = MINIMAP_WIDTH - MINIMAP_PADDING * 2;
  const usableHeight = MINIMAP_HEIGHT - MINIMAP_PADDING * 2;
  const scale = Math.min(usableWidth / worldWidth, usableHeight / worldHeight);
  const originX = MINIMAP_PADDING + (usableWidth - worldWidth * scale) / 2;
  const originY = MINIMAP_PADDING + (usableHeight - worldHeight * scale) / 2;
  const toMap = (targetX: number, targetY: number) => ({
    x: originX + (targetX - worldX) * scale,
    y: originY + (targetY - worldY) * scale,
  });
  return { scale, originX, originY, worldX, worldY, toMap };
}

export function createMinimapProjection(
  snapshot: OtterCanvasSnapshot,
  viewport: OtterCanvasViewport,
  surfaceWidth = SURFACE_WIDTH,
  surfaceHeight = SURFACE_HEIGHT,
): MinimapProjection {
  return withViewRect(minimapTransform(snapshot.bounds), viewport, surfaceWidth, surfaceHeight);
}

function withViewRect(
  transform: ReturnType<typeof minimapTransform>,
  viewport: OtterCanvasViewport,
  surfaceWidth: number,
  surfaceHeight: number,
): MinimapProjection {
  const viewTopLeft = transform.toMap(viewport.offsetX, viewport.offsetY);
  return {
    ...transform,
    viewRect: {
      x: viewTopLeft.x,
      y: viewTopLeft.y,
      w: (surfaceWidth / viewport.scale) * transform.scale,
      h: (surfaceHeight / viewport.scale) * transform.scale,
    },
  };
}

export function worldPointFromMinimap(
  projection: MinimapProjection,
  rect: Pick<DOMRect, "left" | "top" | "width" | "height">,
  clientX: number,
  clientY: number,
): { worldX: number; worldY: number } | null {
  if (!(rect.width > 0) || !(rect.height > 0)) return null;
  const mapX = ((clientX - rect.left) / rect.width) * MINIMAP_WIDTH;
  const mapY = ((clientY - rect.top) / rect.height) * MINIMAP_HEIGHT;
  return {
    worldX: projection.worldX + (mapX - projection.originX) / projection.scale,
    worldY: projection.worldY + (mapY - projection.originY) / projection.scale,
  };
}

export function viewportFromSurfaceDrag(
  drag: {
    startClientX: number;
    startClientY: number;
    origin: OtterCanvasViewport;
    rectWidth: number;
    rectHeight: number;
    surfaceWidth?: number;
    surfaceHeight?: number;
  },
  clientX: number,
  clientY: number,
): OtterCanvasViewport | null {
  if (!(drag.rectWidth > 0) || !(drag.rectHeight > 0)) return null;
  const clientDeltaX = clientX - drag.startClientX;
  const clientDeltaY = clientY - drag.startClientY;
  if (Math.abs(clientDeltaX) <= DRAG_THRESHOLD && Math.abs(clientDeltaY) <= DRAG_THRESHOLD) {
    return null;
  }
  const surfaceW = drag.surfaceWidth ?? SURFACE_WIDTH;
  const surfaceH = drag.surfaceHeight ?? SURFACE_HEIGHT;
  const surfaceDeltaX = (clientDeltaX / drag.rectWidth) * surfaceW;
  const surfaceDeltaY = (clientDeltaY / drag.rectHeight) * surfaceH;
  return {
    scale: drag.origin.scale,
    offsetX: drag.origin.offsetX - surfaceDeltaX / drag.origin.scale,
    offsetY: drag.origin.offsetY - surfaceDeltaY / drag.origin.scale,
  };
}

interface UseOtterCanvasViewportOptions {
  snapshot: OtterCanvasSnapshot;
  hasNodes: boolean;
  revision: string;
  selectedWorkflow: string;
  onNodeSelect: (nodeId: string) => void;
}

export interface OtterCanvasViewportController {
  surfaceWidth: number;
  surfaceHeight: number;
  viewport: OtterCanvasViewport;
  sceneLayout: OtterCanvasLayout;
  sceneTransform: string;
  minimap: MinimapProjection;
  showMinimap: boolean;
  isPanning: boolean;
  surfaceRef: RefObject<HTMLDivElement | null>;
  minimapRef: RefObject<HTMLDivElement | null>;
  handleNodeSelect: (nodeId: string) => void;
  handleWheel: (event: ReactWheelEvent<HTMLDivElement>) => void;
  handlePointerDown: (event: ReactPointerEvent<HTMLDivElement>) => void;
  handleMinimapPointerDown: (event: ReactPointerEvent<HTMLDivElement>) => void;
  handleSurfaceKeyDown: (event: ReactKeyboardEvent<HTMLDivElement>) => void;
  zoomToScale: (scale: number) => void;
  zoomIn: () => void;
  zoomOut: () => void;
  resetViewport: () => void;
  toggleMinimap: () => void;
}

export function useOtterCanvasViewport({
  snapshot,
  hasNodes,
  revision,
  selectedWorkflow,
  onNodeSelect,
}: UseOtterCanvasViewportOptions): OtterCanvasViewportController {
  const [surfaceSize, setSurfaceSize] = useState({ width: SURFACE_WIDTH, height: SURFACE_HEIGHT });
  const [viewport, setViewport] = useState<OtterCanvasViewport | null>(null);
  const [isPanning, setIsPanning] = useState(false);
  const [showMinimap, setShowMinimap] = useState(false);
  const surfaceRef = useRef<HTMLDivElement | null>(null);
  const minimapRef = useRef<HTMLDivElement | null>(null);
  const surfaceDragRef = useRef<SurfaceDrag | null>(null);
  const minimapPointerIdRef = useRef<number | null>(null);
  const suppressClickRef = useRef(false);
  const surfaceSizeRef = useRef(surfaceSize);
  surfaceSizeRef.current = surfaceSize;

  useEffect(() => {
    const element = surfaceRef.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const syncSize = (width: number, height: number) => {
      const nextWidth = Math.max(240, Math.round(width));
      const nextHeight = Math.max(180, Math.round(height));
      setSurfaceSize((prev) =>
        prev.width === nextWidth && prev.height === nextHeight
          ? prev
          : { width: nextWidth, height: nextHeight },
      );
    };
    const rect = element.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) syncSize(rect.width, rect.height);
    const observer = new ResizeObserver((entries) => {
      const box = entries[0]?.contentRect;
      if (box && box.width > 0 && box.height > 0) syncSize(box.width, box.height);
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    setViewport(fitViewport(snapshot, surfaceSizeRef.current.width, surfaceSizeRef.current.height));
    // Snapshot identity intentionally follows the daemon revision contract.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [revision, selectedWorkflow]);

  const effectiveViewport =
    viewport ?? fitViewport(snapshot, surfaceSize.width, surfaceSize.height);
  const viewportRef = useRef(effectiveViewport);
  viewportRef.current = effectiveViewport;
  // Anchor geometry near the graph, not the camera. A pan moves one layer, not every node and wire.
  const { scale, offsetX, offsetY } = effectiveViewport;
  const sceneLayout = useMemo(
    () => viewportLayout(snapshot, { scale, offsetX: snapshot.bounds.x, offsetY: snapshot.bounds.y }),
    [snapshot, scale],
  );
  const panX = ((sceneLayout.worldOriginX - offsetX) * scale / surfaceSize.width) * 100;
  const panY = ((sceneLayout.worldOriginY - offsetY) * scale / surfaceSize.height) * 100;
  const { x, y, width, height } = snapshot.bounds;
  const transform = useMemo(() => minimapTransform({ x, y, width, height }), [x, y, width, height]);
  const minimap = useMemo(
    () => withViewRect(transform, effectiveViewport, surfaceSize.width, surfaceSize.height),
    [transform, effectiveViewport, surfaceSize.width, surfaceSize.height],
  );
  const minimapProjectionRef = useRef(minimap);
  minimapProjectionRef.current = minimap;

  const centerViewportOn = useCallback((worldX: number, worldY: number) => {
    setViewport((current) => {
      const base = current ?? viewportRef.current;
      const { width, height } = surfaceSizeRef.current;
      return {
        scale: base.scale,
        offsetX: worldX - width / 2 / base.scale,
        offsetY: worldY - height / 2 / base.scale,
      };
    });
  }, []);

  useEffect(() => {
    if (!hasNodes) return;
    const handleMove = (event: globalThis.PointerEvent) => {
      if (minimapPointerIdRef.current === event.pointerId) {
        const element = minimapRef.current;
        if (!element) return;
        const point = worldPointFromMinimap(
          minimapProjectionRef.current,
          element.getBoundingClientRect(),
          event.clientX,
          event.clientY,
        );
        if (point) centerViewportOn(point.worldX, point.worldY);
        return;
      }
      const drag = surfaceDragRef.current;
      if (!drag || drag.pointerId !== event.pointerId) return;
      const nextViewport = viewportFromSurfaceDrag(drag, event.clientX, event.clientY);
      if (!nextViewport) return;
      suppressClickRef.current = true;
      setIsPanning(true);
      setViewport(nextViewport);
    };
    const handleUp = (event: globalThis.PointerEvent) => {
      if (surfaceDragRef.current?.pointerId === event.pointerId) surfaceDragRef.current = null;
      if (minimapPointerIdRef.current === event.pointerId) minimapPointerIdRef.current = null;
      if (!surfaceDragRef.current && minimapPointerIdRef.current === null) setIsPanning(false);
    };
    window.addEventListener("pointermove", handleMove);
    window.addEventListener("pointerup", handleUp);
    window.addEventListener("pointercancel", handleUp);
    return () => {
      surfaceDragRef.current = null;
      minimapPointerIdRef.current = null;
      window.removeEventListener("pointermove", handleMove);
      window.removeEventListener("pointerup", handleUp);
      window.removeEventListener("pointercancel", handleUp);
    };
  }, [centerViewportOn, hasNodes]);

  const zoomToScale = useCallback((nextScaleRaw: number) => {
    setViewport((current) => {
      const base = current ?? viewportRef.current;
      const { width, height } = surfaceSizeRef.current;
      const centerX = width / 2;
      const centerY = height / 2;
      const nextScale = Math.min(MAX_SCALE, Math.max(MIN_SCALE, nextScaleRaw));
      if (nextScale === base.scale) return base;
      const worldX = base.offsetX + centerX / base.scale;
      const worldY = base.offsetY + centerY / base.scale;
      return {
        scale: nextScale,
        offsetX: worldX - centerX / nextScale,
        offsetY: worldY - centerY / nextScale,
      };
    });
  }, []);

  const zoomIn = useCallback(() => zoomToScale(viewportRef.current.scale * ZOOM_STEP), [zoomToScale]);
  const zoomOut = useCallback(() => zoomToScale(viewportRef.current.scale / ZOOM_STEP), [zoomToScale]);
  const resetViewport = useCallback(() => {
    setViewport(fitViewport(snapshot, surfaceSizeRef.current.width, surfaceSizeRef.current.height));
  }, [snapshot]);

  const handleWheel = useCallback((event: ReactWheelEvent<HTMLDivElement>) => {
    if (!hasNodes) return;
    event.preventDefault();
    const surface = surfaceRef.current;
    if (!surface) return;
    const rect = surface.getBoundingClientRect();
    const { width, height } = surfaceSizeRef.current;
    const pointerX = ((event.clientX - rect.left) / rect.width) * width;
    const pointerY = ((event.clientY - rect.top) / rect.height) * height;
    setViewport((current) => {
      const base = current ?? viewportRef.current;
      const factor = event.deltaY < 0 ? ZOOM_STEP : 1 / ZOOM_STEP;
      const nextScale = Math.min(MAX_SCALE, Math.max(MIN_SCALE, base.scale * factor));
      if (nextScale === base.scale) return base;
      const worldX = base.offsetX + pointerX / base.scale;
      const worldY = base.offsetY + pointerY / base.scale;
      return {
        scale: nextScale,
        offsetX: worldX - pointerX / nextScale,
        offsetY: worldY - pointerY / nextScale,
      };
    });
  }, [hasNodes]);

  const handlePointerDown = useCallback((event: ReactPointerEvent<HTMLDivElement>) => {
    if (!hasNodes || !event.isPrimary || event.button !== 0) return;
    const surface = surfaceRef.current;
    if (!surface) return;
    const rect = surface.getBoundingClientRect();
    if (!(rect.width > 0) || !(rect.height > 0)) return;
    surfaceDragRef.current = {
      pointerId: event.pointerId,
      startClientX: event.clientX,
      startClientY: event.clientY,
      origin: viewportRef.current,
      rectWidth: rect.width,
      rectHeight: rect.height,
      surfaceWidth: surfaceSizeRef.current.width,
      surfaceHeight: surfaceSizeRef.current.height,
    };
    suppressClickRef.current = false;
  }, [hasNodes]);

  const handleMinimapPointerDown = useCallback((event: ReactPointerEvent<HTMLDivElement>) => {
    if (!hasNodes || !event.isPrimary || event.button !== 0) return;
    event.stopPropagation();
    const element = minimapRef.current;
    if (!element) return;
    minimapPointerIdRef.current = event.pointerId;
    setIsPanning(true);
    const point = worldPointFromMinimap(
      minimapProjectionRef.current,
      element.getBoundingClientRect(),
      event.clientX,
      event.clientY,
    );
    if (point) centerViewportOn(point.worldX, point.worldY);
  }, [centerViewportOn, hasNodes]);

  const handleSurfaceKeyDown = useCallback((event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (!hasNodes || event.target !== event.currentTarget) return;
    const base = viewportRef.current;
    const worldStep = KEYBOARD_PAN_PIXELS / base.scale;
    let next: OtterCanvasViewport | null = null;
    if (event.key === "ArrowLeft") next = { ...base, offsetX: base.offsetX - worldStep };
    else if (event.key === "ArrowRight") next = { ...base, offsetX: base.offsetX + worldStep };
    else if (event.key === "ArrowUp") next = { ...base, offsetY: base.offsetY - worldStep };
    else if (event.key === "ArrowDown") next = { ...base, offsetY: base.offsetY + worldStep };
    else if (event.key === "+" || event.key === "=") zoomIn();
    else if (event.key === "-") zoomOut();
    else if (event.key === "Home") resetViewport();
    else return;
    event.preventDefault();
    if (next) setViewport(next);
  }, [hasNodes, resetViewport, zoomIn, zoomOut]);

  const handleNodeSelect = useCallback((nodeId: string) => {
    if (suppressClickRef.current) {
      suppressClickRef.current = false;
      return;
    }
    onNodeSelect(nodeId);
  }, [onNodeSelect]);

  return {
    surfaceWidth: surfaceSize.width,
    surfaceHeight: surfaceSize.height,
    viewport: effectiveViewport,
    sceneLayout,
    sceneTransform: `translate(${panX}%, ${panY}%)`,
    minimap,
    showMinimap,
    isPanning,
    surfaceRef,
    minimapRef,
    handleNodeSelect,
    handleWheel,
    handlePointerDown,
    handleMinimapPointerDown,
    handleSurfaceKeyDown,
    zoomToScale,
    zoomIn,
    zoomOut,
    resetViewport,
    toggleMinimap: () => setShowMinimap((current) => !current),
  };
}
