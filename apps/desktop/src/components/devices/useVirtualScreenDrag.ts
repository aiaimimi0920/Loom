// Owns pointer-capture drag, zero-gap partition snapping, in-canvas cropping, and slice splitting.
import { useState, type PointerEvent as ReactPointerEvent, type RefObject } from "react";
import type { WallEndpoint, WallLayout, WallRect, WallTile } from "../../services/loomApi/wallTypes.ts";
import { randomId } from "../../services/randomId.ts";
import {
  collectPartitionSnapCandidates,
  computePhysicalScreenClaims,
  normalizedTileCrop,
  pixelCropToNormalized,
  snapCoordinate,
  tilePixelCrop,
} from "../../services/virtualScreenGeometry.ts";

export type CanvasDragState =
  | { kind: "pan"; startX: number; startY: number; tx: number; ty: number }
  | { kind: "marquee"; startWorld: { x: number; y: number }; curWorld: { x: number; y: number } }
  | { kind: "frame-move"; startX: number; startY: number; orig: WallRect }
  | { kind: "frame-resize"; dir: string; startX: number; startY: number; orig: WallRect }
  | { kind: "tile-move"; tileId: string; startX: number; startY: number; orig: WallRect }
  | { kind: "tile-resize"; tileId: string; startX: number; startY: number; orig: WallRect }
  | {
      kind: "tile-crop";
      tileId: string;
      edge: "left" | "right" | "top" | "bottom";
      startX: number;
      startY: number;
      origRect: WallRect;
      origPxCrop: WallRect;
      endpoint: WallEndpoint;
    };

export function useVirtualScreenDrag({
  viewportRef,
  camera,
  setCamera,
  layout,
  allLayouts,
  endpointsById,
  partitionSnap,
  selectedTile,
  onSelectTile,
  onCroppingTileChange,
  onDrawingFrameChange,
  onChangeLayout,
}: {
  viewportRef: RefObject<HTMLDivElement | null>;
  camera: { scale: number; tx: number; ty: number };
  setCamera: React.Dispatch<React.SetStateAction<{ scale: number; tx: number; ty: number }>>;
  layout: WallLayout;
  allLayouts: readonly WallLayout[];
  endpointsById: ReadonlyMap<string, WallEndpoint>;
  partitionSnap: boolean;
  selectedTile: WallTile | null;
  onSelectTile: (tileId: string | null) => void;
  onCroppingTileChange: (tileId: string | null) => void;
  onDrawingFrameChange: (drawing: boolean) => void;
  onChangeLayout: (next: WallLayout) => void;
}) {
  const [drag, setDrag] = useState<CanvasDragState | null>(null);
  const [guides, setGuides] = useState<{ xs: number[]; ys: number[] }>({ xs: [], ys: [] });

  const screenToWorld = (clientX: number, clientY: number) => {
    const rect = viewportRef.current?.getBoundingClientRect();
    const sx = clientX - (rect?.left ?? 0);
    const sy = clientY - (rect?.top ?? 0);
    return { x: (sx - camera.tx) / camera.scale, y: (sy - camera.ty) / camera.scale };
  };

  const beginDrag = (event: ReactPointerEvent<HTMLElement>, next: CanvasDragState) => {
    event.stopPropagation();
    event.currentTarget.setPointerCapture(event.pointerId);
    setDrag(next);
  };

  const handlePointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!drag) return;
    const thresh = 14 / camera.scale;
    if (drag.kind === "pan") {
      setCamera((prev) => ({
        ...prev,
        tx: drag.tx + (event.clientX - drag.startX),
        ty: drag.ty + (event.clientY - drag.startY),
      }));
      return;
    }
    if (drag.kind === "marquee") {
      const raw = screenToWorld(event.clientX, event.clientY);
      if (partitionSnap) {
        const cands = collectPartitionSnapCandidates(layout, allLayouts, endpointsById);
        const sx = snapCoordinate(raw.x, cands.xs, thresh);
        const sy = snapCoordinate(raw.y, cands.ys, thresh);
        setGuides({ xs: sx.guide !== null ? [sx.guide] : [], ys: sy.guide !== null ? [sy.guide] : [] });
        setDrag({ ...drag, curWorld: { x: sx.value, y: sy.value } });
      } else {
        setDrag({ ...drag, curWorld: { x: Math.round(raw.x / 10) * 10, y: Math.round(raw.y / 10) * 10 } });
      }
      return;
    }
    if (drag.kind === "frame-move" || drag.kind === "tile-move") {
      const rawX = drag.orig.x + (event.clientX - drag.startX) / camera.scale;
      const rawY = drag.orig.y + (event.clientY - drag.startY) / camera.scale;
      let nextX = Math.round(rawX / 10) * 10;
      let nextY = Math.round(rawY / 10) * 10;
      const nextGuides: { xs: number[]; ys: number[] } = { xs: [], ys: [] };
      if (partitionSnap) {
        const cands = collectPartitionSnapCandidates(
          layout,
          allLayouts,
          endpointsById,
          drag.kind === "tile-move" ? drag.tileId : undefined,
        );
        if (drag.kind === "tile-move") {
          cands.xs.push(layout.bounds.x, layout.bounds.x + layout.bounds.width);
          cands.ys.push(layout.bounds.y, layout.bounds.y + layout.bounds.height);
        }
        const sL = snapCoordinate(rawX, cands.xs, thresh);
        const sR = snapCoordinate(rawX + drag.orig.width, cands.xs, thresh);
        if (sL.guide !== null) {
          nextX = sL.value;
          nextGuides.xs.push(sL.guide);
        } else if (sR.guide !== null) {
          nextX = sR.value - drag.orig.width;
          nextGuides.xs.push(sR.guide);
        }
        const sT = snapCoordinate(rawY, cands.ys, thresh);
        const sB = snapCoordinate(rawY + drag.orig.height, cands.ys, thresh);
        if (sT.guide !== null) {
          nextY = sT.value;
          nextGuides.ys.push(sT.guide);
        } else if (sB.guide !== null) {
          nextY = sB.value - drag.orig.height;
          nextGuides.ys.push(sB.guide);
        }
      }
      setGuides(nextGuides);
      if (drag.kind === "frame-move") {
        onChangeLayout({ ...layout, bounds: { ...drag.orig, x: nextX, y: nextY } });
      } else {
        onChangeLayout({
          ...layout,
          tiles: layout.tiles.map((t) =>
            t.tileId === drag.tileId ? { ...t, rect: { ...drag.orig, x: nextX, y: nextY } } : t,
          ),
        });
      }
      return;
    }
    if (drag.kind === "frame-resize") {
      const dx = (event.clientX - drag.startX) / camera.scale;
      const dy = (event.clientY - drag.startY) / camera.scale;
      const cands = partitionSnap ? collectPartitionSnapCandidates(layout, allLayouts, endpointsById) : { xs: [], ys: [] };
      const nextGuides: { xs: number[]; ys: number[] } = { xs: [], ys: [] };
      let left = drag.orig.x;
      let right = drag.orig.x + drag.orig.width;
      let top = drag.orig.y;
      let bottom = drag.orig.y + drag.orig.height;

      if (drag.dir.includes("e")) {
        const raw = Math.max(left + 160, right + dx);
        const s = partitionSnap ? snapCoordinate(raw, cands.xs, thresh) : { value: Math.round(raw / 10) * 10, guide: null };
        right = Math.max(left + 160, s.value);
        if (s.guide !== null) nextGuides.xs.push(s.guide);
      }
      if (drag.dir.includes("w")) {
        const raw = Math.min(right - 160, left + dx);
        const s = partitionSnap ? snapCoordinate(raw, cands.xs, thresh) : { value: Math.round(raw / 10) * 10, guide: null };
        left = Math.min(right - 160, s.value);
        if (s.guide !== null) nextGuides.xs.push(s.guide);
      }
      if (drag.dir.includes("s")) {
        const raw = Math.max(top + 120, bottom + dy);
        const s = partitionSnap ? snapCoordinate(raw, cands.ys, thresh) : { value: Math.round(raw / 10) * 10, guide: null };
        bottom = Math.max(top + 120, s.value);
        if (s.guide !== null) nextGuides.ys.push(s.guide);
      }
      if (drag.dir.includes("n")) {
        const raw = Math.min(bottom - 120, top + dy);
        const s = partitionSnap ? snapCoordinate(raw, cands.ys, thresh) : { value: Math.round(raw / 10) * 10, guide: null };
        top = Math.min(bottom - 120, s.value);
        if (s.guide !== null) nextGuides.ys.push(s.guide);
      }
      setGuides(nextGuides);
      onChangeLayout({ ...layout, bounds: { x: left, y: top, width: right - left, height: bottom - top } });
      return;
    }
    if (drag.kind === "tile-resize") {
      const width = Math.max(160, Math.round((drag.orig.width + (event.clientX - drag.startX) / camera.scale) / 20) * 20);
      const height = Math.max(120, Math.round((drag.orig.height + (event.clientY - drag.startY) / camera.scale) / 20) * 20);
      onChangeLayout({
        ...layout,
        tiles: layout.tiles.map((t) => (t.tileId === drag.tileId ? { ...t, rect: { ...drag.orig, width, height } } : t)),
      });
      return;
    }
    if (drag.kind === "tile-crop") {
      const { endpoint, origRect, origPxCrop } = drag;
      const ratioX = origRect.width / origPxCrop.width;
      const ratioY = origRect.height / origPxCrop.height;
      const dHwX = (event.clientX - drag.startX) / (ratioX * camera.scale);
      const dHwY = (event.clientY - drag.startY) / (ratioY * camera.scale);
      const claims = computePhysicalScreenClaims(endpoint, allLayouts, layout.wallId);
      const hwXs = [0, Math.round(endpoint.pixelSize.width / 2), endpoint.pixelSize.width];
      const hwYs = [0, Math.round(endpoint.pixelSize.height / 2), endpoint.pixelSize.height];
      for (const c of claims) {
        hwXs.push(c.pixelRect.x, c.pixelRect.x + c.pixelRect.width);
        hwYs.push(c.pixelRect.y, c.pixelRect.y + c.pixelRect.height);
      }
      const origWorldX = origRect.x - origPxCrop.x * ratioX;
      const origWorldY = origRect.y - origPxCrop.y * ratioY;
      const nextPx = { ...origPxCrop };
      const nextRect = { ...origRect };
      const nextGuides: { xs: number[]; ys: number[] } = { xs: [], ys: [] };

      if (drag.edge === "left") {
        const raw = Math.max(0, Math.min(origPxCrop.x + origPxCrop.width - 120, origPxCrop.x + dHwX));
        const s = partitionSnap ? snapCoordinate(raw, hwXs, 14 / (ratioX * camera.scale)) : { value: Math.round(raw / 10) * 10, guide: null };
        const nx = Math.max(0, Math.min(origPxCrop.x + origPxCrop.width - 120, s.value));
        if (s.guide !== null) nextGuides.xs.push(Math.round(origWorldX + nx * ratioX));
        const d = nx - origPxCrop.x;
        nextPx.x = nx;
        nextPx.width = origPxCrop.width - d;
        nextRect.x = Math.round(origRect.x + d * ratioX);
        nextRect.width = Math.max(120, Math.round(nextPx.width * ratioX));
      } else if (drag.edge === "right") {
        const raw = Math.max(origPxCrop.x + 120, Math.min(endpoint.pixelSize.width, origPxCrop.x + origPxCrop.width + dHwX));
        const s = partitionSnap ? snapCoordinate(raw, hwXs, 14 / (ratioX * camera.scale)) : { value: Math.round(raw / 10) * 10, guide: null };
        const nr = Math.max(origPxCrop.x + 120, Math.min(endpoint.pixelSize.width, s.value));
        if (s.guide !== null) nextGuides.xs.push(Math.round(origWorldX + nr * ratioX));
        nextPx.width = nr - origPxCrop.x;
        nextRect.width = Math.max(120, Math.round(nextPx.width * ratioX));
      } else if (drag.edge === "top") {
        const raw = Math.max(0, Math.min(origPxCrop.y + origPxCrop.height - 90, origPxCrop.y + dHwY));
        const s = partitionSnap ? snapCoordinate(raw, hwYs, 14 / (ratioY * camera.scale)) : { value: Math.round(raw / 10) * 10, guide: null };
        const ny = Math.max(0, Math.min(origPxCrop.y + origPxCrop.height - 90, s.value));
        if (s.guide !== null) nextGuides.ys.push(Math.round(origWorldY + ny * ratioY));
        const d = ny - origPxCrop.y;
        nextPx.y = ny;
        nextPx.height = origPxCrop.height - d;
        nextRect.y = Math.round(origRect.y + d * ratioY);
        nextRect.height = Math.max(90, Math.round(nextPx.height * ratioY));
      } else {
        const raw = Math.max(origPxCrop.y + 90, Math.min(endpoint.pixelSize.height, origPxCrop.y + origPxCrop.height + dHwY));
        const s = partitionSnap ? snapCoordinate(raw, hwYs, 14 / (ratioY * camera.scale)) : { value: Math.round(raw / 10) * 10, guide: null };
        const nb = Math.max(origPxCrop.y + 90, Math.min(endpoint.pixelSize.height, s.value));
        if (s.guide !== null) nextGuides.ys.push(Math.round(origWorldY + nb * ratioY));
        nextPx.height = nb - origPxCrop.y;
        nextRect.height = Math.max(90, Math.round(nextPx.height * ratioY));
      }
      setGuides(nextGuides);
      const normCrop = pixelCropToNormalized(nextPx, endpoint);
      onChangeLayout({
        ...layout,
        tiles: layout.tiles.map((t) => {
          if (t.tileId !== drag.tileId) return t;
          const updated: WallTile = { ...t, rect: nextRect, ...(normCrop ? { crop: normCrop } : {}) };
          if (!normCrop) delete updated.crop;
          return updated;
        }),
      });
    }
  };

  const endDrag = () => {
    if (drag?.kind === "marquee") {
      const x0 = Math.min(drag.startWorld.x, drag.curWorld.x);
      const y0 = Math.min(drag.startWorld.y, drag.curWorld.y);
      const w = Math.abs(drag.curWorld.x - drag.startWorld.x);
      const h = Math.abs(drag.curWorld.y - drag.startWorld.y);
      if (w >= 160 && h >= 120) onChangeLayout({ ...layout, bounds: { x: x0, y: y0, width: w, height: h } });
      onDrawingFrameChange(false);
    }
    setDrag(null);
    setGuides({ xs: [], ys: [] });
  };

  const splitSelected = (axis: "h" | "v") => {
    if (!selectedTile || layout.tiles.length >= 64) return;
    const ep = endpointsById.get(selectedTile.endpointId);
    const px = tilePixelCrop(selectedTile, ep);
    if ((axis === "h" && px.width < 200) || (axis === "v" && px.height < 160)) return;
    const isH = axis === "h";
    const halfPx = Math.round((isH ? px.width : px.height) / 2);
    const halfRect = Math.round((isH ? selectedTile.rect.width : selectedTile.rect.height) / 2);
    const firstCrop = pixelCropToNormalized(isH ? { ...px, width: halfPx } : { ...px, height: halfPx }, ep);
    const secondCrop = pixelCropToNormalized(
      isH ? { ...px, x: px.x + halfPx, width: px.width - halfPx } : { ...px, y: px.y + halfPy(px, halfPx).y, height: px.height - halfPx },
      ep,
    );
    const updatedFirst: WallTile = {
      ...selectedTile,
      rect: isH ? { ...selectedTile.rect, width: halfRect } : { ...selectedTile.rect, height: halfRect },
      ...(firstCrop ? { crop: firstCrop } : {}),
    };
    if (!firstCrop) delete updatedFirst.crop;
    const second: WallTile = {
      tileId: `tile-${randomId()}`,
      endpointId: selectedTile.endpointId,
      rect: isH
        ? { x: selectedTile.rect.x + halfRect + 80, y: selectedTile.rect.y, width: selectedTile.rect.width - halfRect, height: selectedTile.rect.height }
        : { x: selectedTile.rect.x, y: selectedTile.rect.y + halfRect + 80, width: selectedTile.rect.width, height: selectedTile.rect.height - halfRect },
      ...(secondCrop ? { crop: secondCrop } : {}),
      rotation: selectedTile.rotation,
    };
    onChangeLayout({
      ...layout,
      tiles: [...layout.tiles.map((t) => (t.tileId === selectedTile.tileId ? updatedFirst : t)), second],
    });
    onSelectTile(second.tileId);
    onCroppingTileChange(null);
  };

  const resetSelectedCrop = () => {
    if (!selectedTile) return;
    const norm = normalizedTileCrop(selectedTile);
    const sx = selectedTile.rect.width / norm.width;
    const sy = selectedTile.rect.height / norm.height;
    const restored: WallTile = {
      tileId: selectedTile.tileId,
      endpointId: selectedTile.endpointId,
      rect: {
        x: Math.round(selectedTile.rect.x - norm.x * sx),
        y: Math.round(selectedTile.rect.y - norm.y * sy),
        width: Math.round(sx),
        height: Math.round(sy),
      },
      rotation: selectedTile.rotation,
    };
    onChangeLayout({ ...layout, tiles: layout.tiles.map((t) => (t.tileId === selectedTile.tileId ? restored : t)) });
  };

  return { drag, setDrag, guides, screenToWorld, beginDrag, handlePointerMove, endDrag, splitSelected, resetSelectedCrop };
}

function halfPy(px: WallRect, half: number) {
  return { y: px.y + half };
}
