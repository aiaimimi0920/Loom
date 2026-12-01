// Collapsible right-side parameter drawer for virtual screen bounds, physical tile placement, and pixel crop.
import { useRef } from "react";
import { Button, Input, Select } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type { WallEndpoint, WallLayout, WallRect, WallRotation, WallTile } from "../../services/loomApi/wallTypes.ts";
import {
  PHYSICAL_SCREEN_COLOR,
  pixelCropToNormalized,
  themeForColor,
  tilePixelCrop,
  VIRTUAL_SCREEN_PALETTE,
} from "../../services/virtualScreenGeometry.ts";

function CompactCoordCell({
  prefix,
  value,
  min,
  max,
  disabled,
  onCommit,
}: {
  prefix: string;
  value: number;
  min?: number;
  max?: number;
  disabled?: boolean;
  onCommit: (next: number) => void;
}) {
  return (
    <label className="vs-coord-cell">
      <span className="vs-coord-cell__prefix">{prefix}</span>
      <Input
        compact
        type="number"
        step={10}
        min={min}
        max={max}
        disabled={disabled}
        value={Number.isFinite(value) ? Math.round(value) : ""}
        onChange={(event) => {
          const parsed = event.currentTarget.valueAsNumber;
          if (Number.isFinite(parsed)) onCommit(Math.round(parsed));
        }}
      />
    </label>
  );
}

export function VirtualScreenInspectorDrawer({
  open,
  onClose,
  layout,
  colorIndex,
  persisted,
  canDelete,
  busy,
  selectedTile,
  selectedEndpoint,
  onChangeLayout,
  onDeleteWall,
  onDuplicateTile,
  onOpenContentDialog,
}: {
  open: boolean;
  onClose: () => void;
  layout: WallLayout;
  colorIndex: number;
  persisted: boolean;
  canDelete: boolean;
  busy: boolean;
  selectedTile: WallTile | null;
  selectedEndpoint: WallEndpoint | undefined;
  onChangeLayout: (next: WallLayout) => void;
  onDeleteWall: () => void;
  onDuplicateTile: () => void;
  onOpenContentDialog: (trigger: HTMLElement | null) => void;
}) {
  const { t } = useUiText();
  const contentBtnRef = useRef<HTMLButtonElement>(null);
  if (!open) return null;

  const theme = themeForColor(layout.color, colorIndex);
  const updateBounds = (patch: Partial<WallRect>) => {
    const next = { ...layout.bounds, ...patch };
    next.width = Math.max(160, next.width);
    next.height = Math.max(120, next.height);
    onChangeLayout({ ...layout, bounds: next });
  };

  const updateTile = (patch: Partial<WallTile>) => {
    if (!selectedTile) return;
    onChangeLayout({
      ...layout,
      tiles: layout.tiles.map((item) => (item.tileId === selectedTile.tileId ? { ...item, ...patch } : item)),
    });
  };

  const pxCrop = selectedTile ? tilePixelCrop(selectedTile, selectedEndpoint) : null;
  const maxW = selectedEndpoint?.pixelSize.width ?? 16384;
  const maxH = selectedEndpoint?.pixelSize.height ?? 16384;

  const updatePixelCrop = (patch: Partial<WallRect>) => {
    if (!selectedTile || !pxCrop) return;
    const raw = { ...pxCrop, ...patch };
    const x = Math.max(0, Math.min(maxW - 64, raw.x));
    const y = Math.max(0, Math.min(maxH - 64, raw.y));
    const width = Math.max(64, Math.min(maxW - x, raw.width));
    const height = Math.max(64, Math.min(maxH - y, raw.height));
    const nextCrop = pixelCropToNormalized({ x, y, width, height }, selectedEndpoint);
    const nextTile: WallTile = { ...selectedTile, ...(nextCrop ? { crop: nextCrop } : {}) };
    if (!nextCrop) delete nextTile.crop;
    onChangeLayout({
      ...layout,
      tiles: layout.tiles.map((item) => (item.tileId === selectedTile.tileId ? nextTile : item)),
    });
  };

  return (
    <aside className="vs-inspector-drawer" aria-label={t("devices.virtualScreen.parameters")}>
      <header className="vs-inspector-drawer__header">
        <strong>{t("devices.virtualScreen.parameters")}</strong>
        <Button compact variant="quiet" onClick={onClose} aria-label={t("devices.wall.closeEditorAction")}>
          ×
        </Button>
      </header>

      <div className="vs-inspector-drawer__body">
        <section className="vs-inspector-section">
          <div className="vs-inspector-section__head">
            <span className="vs-inspector-section__title">
              <span className="vs-color-dot" style={{ background: theme.hex }} />
              <strong>{t("devices.virtualScreen.heading")}</strong>
            </span>
            <div className="vs-palette-swatches">
              {VIRTUAL_SCREEN_PALETTE.map((swatch) => (
                <Button
                  key={swatch.hex}
                  compact
                  variant="quiet"
                  className="vs-swatch-btn"
                  aria-pressed={theme.hex.toLowerCase() === swatch.hex.toLowerCase()}
                  onClick={() => onChangeLayout({ ...layout, color: swatch.hex })}
                >
                  <span className="vs-color-dot" style={{ background: swatch.hex }} />
                </Button>
              ))}
            </div>
          </div>

          <div className="vs-inspector-row">
            <span>{t("devices.common.name")}</span>
            <Input
              compact
              maxLength={128}
              value={layout.name ?? ""}
              placeholder={layout.wallId}
              disabled={busy}
              onChange={(event) => {
                const val = event.target.value;
                const next = { ...layout };
                if (val.trim()) next.name = val;
                else delete next.name;
                onChangeLayout(next);
              }}
            />
          </div>

          <div className="vs-inspector-row">
            <span>{t("devices.virtualScreen.idLabel")}</span>
            <code className="vs-id-chip" style={{ color: theme.hex }} title={layout.wallId}>
              {layout.wallId}
            </code>
          </div>

          <div className="vs-coord-grid">
            <CompactCoordCell prefix="X" value={layout.bounds.x} disabled={busy} onCommit={(x) => updateBounds({ x })} />
            <CompactCoordCell prefix="Y" value={layout.bounds.y} disabled={busy} onCommit={(y) => updateBounds({ y })} />
            <CompactCoordCell
              prefix="W"
              value={layout.bounds.width}
              min={160}
              disabled={busy}
              onCommit={(width) => updateBounds({ width })}
            />
            <CompactCoordCell
              prefix="H"
              value={layout.bounds.height}
              min={120}
              disabled={busy}
              onCommit={(height) => updateBounds({ height })}
            />
          </div>

          <div className="vs-inspector-actions">
            <Button
              ref={contentBtnRef}
              compact
              variant="secondary"
              disabled={busy}
              onClick={() => onOpenContentDialog(contentBtnRef.current)}
            >
              {t("devices.virtualScreen.displayAndSources")}
            </Button>
            {persisted || canDelete ? (
              <Button compact variant="danger" disabled={busy || (!persisted && !canDelete)} onClick={onDeleteWall}>
                {t("devices.virtualScreen.deleteAction")}
              </Button>
            ) : null}
          </div>
        </section>

        {selectedTile && pxCrop ? (
          <>
            <section className="vs-inspector-section">
              <div className="vs-inspector-section__head">
                <span className="vs-inspector-section__title">
                  <span className="vs-color-dot" style={{ background: PHYSICAL_SCREEN_COLOR }} />
                  <strong>{t("devices.virtualScreen.physicalPlacement")}</strong>
                </span>
                <code className="vs-hw-code" style={{ color: PHYSICAL_SCREEN_COLOR }}>
                  {selectedTile.endpointId}
                </code>
              </div>
              <div className="vs-coord-grid">
                <CompactCoordCell
                  prefix="X"
                  value={selectedTile.rect.x}
                  disabled={busy}
                  onCommit={(x) => updateTile({ rect: { ...selectedTile.rect, x } })}
                />
                <CompactCoordCell
                  prefix="Y"
                  value={selectedTile.rect.y}
                  disabled={busy}
                  onCommit={(y) => updateTile({ rect: { ...selectedTile.rect, y } })}
                />
                <CompactCoordCell
                  prefix="W"
                  value={selectedTile.rect.width}
                  min={120}
                  disabled={busy}
                  onCommit={(width) => updateTile({ rect: { ...selectedTile.rect, width: Math.max(120, width) } })}
                />
                <CompactCoordCell
                  prefix="H"
                  value={selectedTile.rect.height}
                  min={90}
                  disabled={busy}
                  onCommit={(height) => updateTile({ rect: { ...selectedTile.rect, height: Math.max(90, height) } })}
                />
              </div>
            </section>

            <section className="vs-inspector-section">
              <div className="vs-inspector-section__head">
                <strong>{t("devices.virtualScreen.physicalCrop")}</strong>
              </div>
              <div className="vs-coord-grid">
                <CompactCoordCell
                  prefix="X"
                  value={pxCrop.x}
                  min={0}
                  max={maxW - 64}
                  disabled={busy}
                  onCommit={(x) => updatePixelCrop({ x })}
                />
                <CompactCoordCell
                  prefix="Y"
                  value={pxCrop.y}
                  min={0}
                  max={maxH - 64}
                  disabled={busy}
                  onCommit={(y) => updatePixelCrop({ y })}
                />
                <CompactCoordCell
                  prefix="W"
                  value={pxCrop.width}
                  min={64}
                  max={maxW}
                  disabled={busy}
                  onCommit={(width) => updatePixelCrop({ width })}
                />
                <CompactCoordCell
                  prefix="H"
                  value={pxCrop.height}
                  min={64}
                  max={maxH}
                  disabled={busy}
                  onCommit={(height) => updatePixelCrop({ height })}
                />
              </div>

              <div className="vs-inspector-bottom-grid">
                <label className="vs-coord-cell">
                  <span className="vs-coord-cell__prefix">{t("devices.virtualScreen.rotationLabel")}</span>
                  <Select
                    value={selectedTile.rotation}
                    disabled={busy}
                    onChange={(event) => updateTile({ rotation: event.target.value as WallRotation })}
                  >
                    <option value="deg0">0°</option>
                    <option value="deg90">90°</option>
                    <option value="deg180">180°</option>
                    <option value="deg270">270°</option>
                  </Select>
                </label>
                <Button compact variant="secondary" disabled={busy} onClick={onDuplicateTile}>
                  {t("devices.virtualScreen.duplicateSlice")}
                </Button>
              </div>
            </section>
          </>
        ) : null}
      </div>
    </aside>
  );
}
