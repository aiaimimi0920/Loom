// Interactive 2D spatial canvas for arranging physical screen slices and framing virtual screens.
import { useEffect, useMemo, useRef, useState } from "react";
import { Button } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type { WallEndpoint, WallLayout } from "../../services/loomApi/wallTypes.ts";
import {
  collectPartitionSnapCandidates,
  computePhysicalScreenClaims,
  isTileCropped,
  normalizedTileCrop,
  PHYSICAL_SCREEN_COLOR,
  projectClaimToTileWorld,
  projectWorldRectToScreen,
  snapCoordinate,
  themeForColor,
  tilePixelCrop,
} from "../../services/virtualScreenGeometry.ts";
import { useVirtualScreenDrag } from "./useVirtualScreenDrag.ts";

const FRAME_HANDLES = [
  { dir: "nw", className: "vs-frame-handle vs-frame-handle--nw" },
  { dir: "ne", className: "vs-frame-handle vs-frame-handle--ne" },
  { dir: "sw", className: "vs-frame-handle vs-frame-handle--sw" },
  { dir: "se", className: "vs-frame-handle vs-frame-handle--se" },
  { dir: "n", className: "vs-frame-handle vs-frame-handle--n" },
  { dir: "s", className: "vs-frame-handle vs-frame-handle--s" },
  { dir: "w", className: "vs-frame-handle vs-frame-handle--w" },
  { dir: "e", className: "vs-frame-handle vs-frame-handle--e" },
] as const;

export function VirtualScreenCanvas({
  layout,
  colorIndex,
  allLayouts,
  endpointsById,
  deviceNamesByEndpoint,
  selectedTileId,
  onSelectTile,
  croppingTileId,
  onCroppingTileChange,
  drawingFrame,
  onDrawingFrameChange,
  partitionSnap,
  fitTrigger,
  onOpenDrawer,
  onChangeLayout,
  onDropEndpoint,
  onZoomPercentChange,
}: {
  layout: WallLayout;
  colorIndex: number;
  allLayouts: readonly WallLayout[];
  endpointsById: ReadonlyMap<string, WallEndpoint>;
  deviceNamesByEndpoint: ReadonlyMap<string, string>;
  selectedTileId: string | null;
  onSelectTile: (tileId: string | null) => void;
  croppingTileId: string | null;
  onCroppingTileChange: (tileId: string | null) => void;
  drawingFrame: boolean;
  onDrawingFrameChange: (drawing: boolean) => void;
  partitionSnap: boolean;
  fitTrigger: number;
  onOpenDrawer: () => void;
  onChangeLayout: (next: WallLayout) => void;
  onDropEndpoint: (endpointId: string, dropWorld: { x: number; y: number }) => void;
  onZoomPercentChange: (percent: number) => void;
}) {
  const { t, tf } = useUiText();
  const viewportRef = useRef<HTMLDivElement>(null);
  const [camera, setCamera] = useState({ scale: 0.12, tx: 64, ty: 64 });

  const theme = themeForColor(layout.color, colorIndex);
  const selectedTile = useMemo(
    () => layout.tiles.find((item) => item.tileId === selectedTileId) ?? null,
    [layout.tiles, selectedTileId],
  );

  useEffect(() => {
    const vp = viewportRef.current;
    if (!vp || vp.clientWidth === 0) return;
    let minX = layout.bounds.x;
    let minY = layout.bounds.y;
    let maxX = layout.bounds.x + layout.bounds.width;
    let maxY = layout.bounds.y + layout.bounds.height;
    for (const tile of layout.tiles) {
      const norm = normalizedTileCrop(tile);
      const sx = tile.rect.width / norm.width;
      const sy = tile.rect.height / norm.height;
      const gx = tile.rect.x - norm.x * sx;
      const gy = tile.rect.y - norm.y * sy;
      minX = Math.min(minX, gx, tile.rect.x);
      minY = Math.min(minY, gy, tile.rect.y);
      maxX = Math.max(maxX, gx + sx, tile.rect.x + tile.rect.width);
      maxY = Math.max(maxY, gy + sy, tile.rect.y + tile.rect.height);
    }
    const sceneW = Math.max(3840, maxX - minX);
    const sceneH = Math.max(2160, maxY - minY);
    const padL = 48;
    const padR = 48;
    const padT = 58;
    const padB = 44;
    const availW = Math.max(220, vp.clientWidth - padL - padR);
    const availH = Math.max(180, vp.clientHeight - padT - padB);
    const scale = Math.min(availW / sceneW, availH / sceneH, 0.24);
    const boxW = maxX - minX;
    const boxH = maxY - minY;
    const tx = Math.round(padL + (availW - boxW * scale) / 2 - minX * scale);
    const ty = Math.round(padT + (availH - boxH * scale) / 2 - minY * scale);
    setCamera({ scale, tx, ty });
    onZoomPercentChange(Math.round(scale * 100));
  }, [layout.wallId, fitTrigger]);

  const { drag, setDrag, guides, screenToWorld, beginDrag, handlePointerMove, endDrag, splitSelected, resetSelectedCrop } =
    useVirtualScreenDrag({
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
    });

  const frameBox = projectWorldRectToScreen(layout.bounds, camera);
  const marqueeBox =
    drag?.kind === "marquee"
      ? projectWorldRectToScreen(
          {
            x: Math.min(drag.startWorld.x, drag.curWorld.x),
            y: Math.min(drag.startWorld.y, drag.curWorld.y),
            width: Math.max(1, Math.abs(drag.curWorld.x - drag.startWorld.x)),
            height: Math.max(1, Math.abs(drag.curWorld.y - drag.startWorld.y)),
          },
          camera,
        )
      : null;

  return (
    <div
      ref={viewportRef}
      className={`vs-canvas-viewport${drawingFrame ? " vs-canvas-viewport--crosshair" : ""}`}
      onPointerDown={(event) => {
        if (event.target !== event.currentTarget) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        if (drawingFrame) {
          const raw = screenToWorld(event.clientX, event.clientY);
          const thresh = 14 / camera.scale;
          const cands = partitionSnap ? collectPartitionSnapCandidates(layout, allLayouts, endpointsById) : { xs: [], ys: [] };
          const sx = partitionSnap ? snapCoordinate(raw.x, cands.xs, thresh).value : Math.round(raw.x / 10) * 10;
          const sy = partitionSnap ? snapCoordinate(raw.y, cands.ys, thresh).value : Math.round(raw.y / 10) * 10;
          setDrag({ kind: "marquee", startWorld: { x: sx, y: sy }, curWorld: { x: sx, y: sy } });
          return;
        }
        onCroppingTileChange(null);
        onSelectTile(null);
        setDrag({ kind: "pan", startX: event.clientX, startY: event.clientY, tx: camera.tx, ty: camera.ty });
      }}
      onPointerMove={handlePointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onWheel={(event) => {
        if ((event.target as HTMLElement | null)?.closest(".vs-inspector-drawer")) return;
        event.preventDefault();
        const rect = viewportRef.current?.getBoundingClientRect();
        const mx = event.clientX - (rect?.left ?? 0);
        const my = event.clientY - (rect?.top ?? 0);
        const factor = event.deltaY < 0 ? 1.1 : 0.9;
        const nextScale = Math.max(0.03, Math.min(0.65, camera.scale * factor));
        const tx = Math.round(mx - ((mx - camera.tx) / camera.scale) * nextScale);
        const ty = Math.round(my - ((my - camera.ty) / camera.scale) * nextScale);
        setCamera({ scale: nextScale, tx, ty });
        onZoomPercentChange(Math.round(nextScale * 100));
      }}
      onDragOver={(event) => event.preventDefault()}
      onDrop={(event) => {
        event.preventDefault();
        const endpointId = event.dataTransfer.getData("text/plain");
        if (endpointId) onDropEndpoint(endpointId, screenToWorld(event.clientX, event.clientY));
      }}
    >
      {selectedTile && !drawingFrame ? (
        <div className="vs-floating-toolbar" onPointerDown={(e) => e.stopPropagation()}>
          <span className="vs-color-dot" style={{ background: PHYSICAL_SCREEN_COLOR }} />
          <Button
            compact
            variant={croppingTileId === selectedTile.tileId ? "primary" : "quiet"}
            onClick={() => onCroppingTileChange(croppingTileId === selectedTile.tileId ? null : selectedTile.tileId)}
          >
            {t("devices.virtualScreen.cropAction")}
          </Button>
          <span className="vs-toolbar-divider" />
          <Button compact variant="quiet" onClick={() => splitSelected("h")}>
            {t("devices.virtualScreen.splitHorizontal")}
          </Button>
          <Button compact variant="quiet" onClick={() => splitSelected("v")}>
            {t("devices.virtualScreen.splitVertical")}
          </Button>
          <Button compact variant="quiet" onClick={resetSelectedCrop}>
            {t("devices.virtualScreen.fullScreen")}
          </Button>
          <span className="vs-toolbar-divider" />
          <Button
            compact
            variant="danger"
            onClick={() => {
              onChangeLayout({ ...layout, tiles: layout.tiles.filter((t) => t.tileId !== selectedTile.tileId) });
              onCroppingTileChange(null);
              onSelectTile(null);
            }}
          >
            {t("devices.virtualScreen.removeSlice")}
          </Button>
        </div>
      ) : null}

      <div className="vs-world-layer">
        {layout.tiles.map((tile) => {
          const ep = endpointsById.get(tile.endpointId);
          const isCropped = isTileCropped(tile);
          const isCropping = croppingTileId === tile.tileId && Boolean(ep);
          if (!ep || (!isCropped && !isCropping)) return null;
          const norm = normalizedTileCrop(tile);
          const fullW = tile.rect.width / norm.width;
          const fullH = tile.rect.height / norm.height;
          const origWorld = { x: tile.rect.x - norm.x * fullW, y: tile.rect.y - norm.y * fullH, width: fullW, height: fullH };
          const box = projectWorldRectToScreen(origWorld, camera);
          const otherClaims = computePhysicalScreenClaims(ep, allLayouts, layout.wallId);
          return (
            <div
              key={`ghost:${tile.tileId}`}
              className={`vs-phys-ghost${isCropping || tile.tileId === selectedTileId ? " vs-phys-ghost--active" : ""}`}
              style={{ left: box.left, top: box.top, width: box.width, height: box.height }}
            >
              {otherClaims.map((claim) => {
                const cBox = projectWorldRectToScreen(projectClaimToTileWorld(claim, tile), camera);
                return (
                  <div
                    key={`${claim.wallId}:${claim.pixelRect.x}:${claim.pixelRect.y}`}
                    className="vs-claim-ghost"
                    style={{
                      left: cBox.left - box.left,
                      top: cBox.top - box.top,
                      width: cBox.width,
                      height: cBox.height,
                      background: claim.theme.soft,
                      outlineColor: claim.theme.hex,
                    }}
                  />
                );
              })}
              <span className="vs-phys-ghost__tag">
                {tf("devices.virtualScreen.originalScreenTag", {
                  name: ep.display?.name ?? ep.outputId,
                  width: ep.pixelSize.width,
                  height: ep.pixelSize.height,
                })}
              </span>
            </div>
          );
        })}

        {layout.tiles.map((tile) => {
          const ep = endpointsById.get(tile.endpointId);
          const box = projectWorldRectToScreen(tile.rect, camera);
          const isSel = tile.tileId === selectedTileId;
          const otherClaims = ep ? computePhysicalScreenClaims(ep, allLayouts, layout.wallId) : [];
          const devName = deviceNamesByEndpoint.get(tile.endpointId);
          const screenName = ep?.display?.name ?? ep?.outputId ?? tile.endpointId;
          return (
            <div
              key={tile.tileId}
              className={`vs-phys-tile${isSel ? " vs-phys-tile--selected" : ""}${drawingFrame ? " vs-phys-tile--passthrough" : ""}`}
              style={{ left: box.left, top: box.top, width: box.width, height: box.height }}
              onDoubleClick={(event) => {
                event.stopPropagation();
                onSelectTile(tile.tileId);
                onOpenDrawer();
              }}
              onPointerDown={(event) => {
                if (drawingFrame) return;
                onSelectTile(tile.tileId);
                beginDrag(event, {
                  kind: "tile-move",
                  tileId: tile.tileId,
                  startX: event.clientX,
                  startY: event.clientY,
                  orig: { ...tile.rect },
                });
              }}
            >
              {otherClaims.map((claim) => {
                const cBox = projectWorldRectToScreen(projectClaimToTileWorld(claim, tile), camera);
                return (
                  <div
                    key={`${claim.wallId}:${claim.pixelRect.x}:${claim.pixelRect.y}`}
                    className="vs-claim-overlay"
                    style={{
                      left: cBox.left - box.left,
                      top: cBox.top - box.top,
                      width: cBox.width,
                      height: cBox.height,
                      background: claim.theme.fill,
                      outlineColor: claim.theme.hex,
                    }}
                  >
                    <span className="vs-claim-overlay__tag" style={{ background: claim.theme.hex, color: claim.theme.text }}>
                      {claim.wallName}
                    </span>
                  </div>
                );
              })}
              <div className="vs-phys-tile__label">
                <strong>{devName ? `${devName} · ${screenName}` : screenName}</strong>
                <span>
                  {Math.round(tile.rect.width)}×{Math.round(tile.rect.height)}
                </span>
              </div>
            </div>
          );
        })}

        <div
          className="vs-virt-frame"
          style={{
            left: frameBox.left,
            top: frameBox.top,
            width: frameBox.width,
            height: frameBox.height,
            outlineColor: theme.hex,
          }}
        >
          <div
            className="vs-virt-frame__tag"
            style={{ background: theme.hex, color: theme.text }}
            onPointerDown={(event) =>
              beginDrag(event, {
                kind: "frame-move",
                startX: event.clientX,
                startY: event.clientY,
                orig: { ...layout.bounds },
              })
            }
          >
            {layout.name ?? layout.wallId} ({layout.wallId}) · {Math.round(layout.bounds.width)}×{Math.round(layout.bounds.height)}
          </div>
          {FRAME_HANDLES.map((h) => (
            <div
              key={h.dir}
              className={h.className}
              style={{ background: theme.hex }}
              onPointerDown={(event) =>
                beginDrag(event, {
                  kind: "frame-resize",
                  dir: h.dir,
                  startX: event.clientX,
                  startY: event.clientY,
                  orig: { ...layout.bounds },
                })
              }
            />
          ))}
        </div>

        {guides.xs.map((wx) => {
          const sx = Math.round(wx * camera.scale + camera.tx);
          return <div key={`gx:${wx}`} className="vs-snap-guide vs-snap-guide--v" style={{ left: sx, borderColor: theme.hex }} />;
        })}
        {guides.ys.map((wy) => {
          const sy = Math.round(wy * camera.scale + camera.ty);
          return <div key={`gy:${wy}`} className="vs-snap-guide vs-snap-guide--h" style={{ top: sy, borderColor: theme.hex }} />;
        })}

        {selectedTile && !drawingFrame
          ? (() => {
              const ep = endpointsById.get(selectedTile.endpointId);
              const box = projectWorldRectToScreen(selectedTile.rect, camera);
              const isCropping = croppingTileId === selectedTile.tileId && Boolean(ep);
              return (
                <div
                  className="vs-selected-ctrl"
                  style={{ left: box.left, top: box.top, width: box.width, height: box.height }}
                >
                  {isCropping && ep ? (
                    (["left", "right", "top", "bottom"] as const).map((edge) => (
                      <div
                        key={edge}
                        className={`vs-crop-handle vs-crop-handle--${edge}`}
                        onPointerDown={(event) =>
                          beginDrag(event, {
                            kind: "tile-crop",
                            tileId: selectedTile.tileId,
                            edge,
                            startX: event.clientX,
                            startY: event.clientY,
                            origRect: { ...selectedTile.rect },
                            origPxCrop: tilePixelCrop(selectedTile, ep),
                            endpoint: ep,
                          })
                        }
                      />
                    ))
                  ) : (
                    <div
                      className="vs-tile-resize-dot"
                      onPointerDown={(event) =>
                        beginDrag(event, {
                          kind: "tile-resize",
                          tileId: selectedTile.tileId,
                          startX: event.clientX,
                          startY: event.clientY,
                          orig: { ...selectedTile.rect },
                        })
                      }
                    />
                  )}
                </div>
              );
            })()
          : null}
      </div>

      {marqueeBox ? (
        <div
          className="vs-marquee-box"
          style={{
            left: marqueeBox.left,
            top: marqueeBox.top,
            width: marqueeBox.width,
            height: marqueeBox.height,
            outlineColor: theme.hex,
            background: theme.soft,
          }}
        />
      ) : null}

      {layout.tiles.length === 0 ? <div className="vs-canvas-empty">{t("devices.virtualScreen.emptyCanvas")}</div> : null}
    </div>
  );
}
