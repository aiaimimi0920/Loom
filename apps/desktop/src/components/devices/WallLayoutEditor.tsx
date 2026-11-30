import { useState } from "react";
import { Badge, Button, Checkbox, Disclosure, Field, Input, Notice, Select } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type { WallLayout, WallSourceOption, WallState, WallRotation } from "../../services/loomApi/wallTypes.ts";
import { addWallPlacement, addWallTile, boundingWall } from "./wallDraft.ts";
import { WallGeometryFields, WallNumber } from "./WallGeometryFields.tsx";
import { WallLayoutPreview } from "./WallLayoutPreview.tsx";
import { WallImageImport } from "./WallImageImport.tsx";
import { layoutImageSources } from "../../services/loomApi/wallSources.ts";

export function WallLayoutEditor({
  baseUrl,
  layout,
  state,
  sources: inventory,
  persisted,
  onChange,
}: {
  baseUrl: string;
  layout: WallLayout;
  state: WallState;
  sources: WallSourceOption[];
  persisted: boolean;
  onChange: (layout: WallLayout) => void;
}) {
  const { t, tf } = useUiText();
  const [sourceKey, setSourceKey] = useState("");
  const [imported, setImported] = useState<WallSourceOption[]>([]);
  const sources = [
    ...new Map(
      [...layoutImageSources([...state.layouts, layout]), ...inventory, ...imported].map((entry) => [
        `${entry.source.kind}:${entry.source.id}`,
        entry,
      ]),
    ).values(),
  ];
  const available = state.endpoints.filter(
    ({ endpoint }) =>
      !state.layouts.some(
        (wall) => wall.wallId !== layout.wallId && wall.tiles.some((t) => t.endpointId === endpoint.endpointId),
      ) && !layout.tiles.some((t) => t.endpointId === endpoint.endpointId),
  );
  const source = sources.find((entry) => `${entry.source.kind}:${entry.source.id}` === sourceKey);
  return (
    <div className="wall-editor">
      <div className="loom-device-settings__fields">
        <Field label={t("devices.wall.editor.wallIdLabel")}>
          <Input
            value={layout.wallId}
            disabled={persisted}
            maxLength={160}
            onChange={(event) => onChange({ ...layout, wallId: event.target.value })}
          />
        </Field>
      </div>
      <div className="wall-editor__block">
        <WallGeometryFields
          label={t("devices.wall.editor.boundsLabel")}
          rect={layout.bounds}
          onChange={(bounds) => onChange({ ...layout, bounds })}
        />
        <WallLayoutPreview layout={layout} />
      </div>
      <section aria-label={t("devices.wall.editor.arrangeTilesAriaLabel")}>
        <header className="settings-group-band">
          <span className="settings-group-band__title">
            <h3>{t("devices.wall.editor.tilesHeading")}</h3>
          </span>
          <Button
            compact
            variant="quiet"
            disabled={!layout.tiles.length}
            onClick={() => onChange({ ...layout, bounds: boundingWall(layout.tiles.map((t) => t.rect)) })}
          >
            {t("devices.wall.editor.fitWallToTiles")}
          </Button>
        </header>
        <div className="loom-device-settings__fields">
          <Field label={t("devices.wall.editor.addOutputLabel")}>
            <Select
              value=""
              disabled={layout.tiles.length >= 64}
              onChange={(event) => {
                const selected = available.find((e) => e.endpoint.endpointId === event.target.value);
                if (selected) onChange(addWallTile(layout, selected.endpoint));
              }}
            >
              <option value="">
                {available.length ? t("devices.wall.editor.selectOutputPlaceholder") : t("devices.wall.editor.noUnassignedOutputs")}
              </option>
              {available.map(({ endpoint, online }) => (
                <option key={endpoint.endpointId} value={endpoint.endpointId}>
                  {endpoint.deviceId} / {endpoint.outputId} · {online ? t("devices.status.online") : t("devices.status.offline")}
                </option>
              ))}
            </Select>
          </Field>
        </div>
        {layout.tiles.map((tile, index) => (
          <Disclosure
            className="wall-row"
            key={tile.tileId}
            defaultOpen
            title={
              <span className="wall-row-title" title={tile.endpointId}>
                #{index + 1} · {tile.endpointId}
              </span>
            }
          >
            <div className="wall-editor__block">
              <WallGeometryFields
                label={t("devices.wall.editor.tileFootprintLabel")}
                rect={tile.rect}
                onChange={(rect) =>
                  onChange({ ...layout, tiles: layout.tiles.map((t) => (t.tileId === tile.tileId ? { ...t, rect } : t)) })
                }
              />
            </div>
            <div className="loom-device-settings__fields">
              <Field label={t("devices.wall.editor.clockwiseRotationLabel")}>
                <Select
                  value={tile.rotation}
                  onChange={(event) =>
                    onChange({
                      ...layout,
                      tiles: layout.tiles.map((t) =>
                        t.tileId === tile.tileId ? { ...t, rotation: event.target.value as WallRotation } : t,
                      ),
                    })
                  }
                >
                  {[0, 90, 180, 270].map((rotation) => (
                    <option key={rotation} value={`deg${rotation}`}>
                      {rotation}°
                    </option>
                  ))}
                </Select>
              </Field>
            </div>
            <div className="device-sheet-footer">
              <Button
                variant="quiet"
                aria-label={tf("devices.wall.editor.removeTileAriaLabel", { id: tile.tileId })}
                onClick={() => onChange({ ...layout, tiles: layout.tiles.filter((t) => t.tileId !== tile.tileId) })}
              >
                {t("devices.wall.editor.removeFromDraft")}
              </Button>
            </div>
          </Disclosure>
        ))}
      </section>
      <section aria-label={t("devices.wall.editor.placeContentAriaLabel")}>
        <header className="settings-group-band">
          <span className="settings-group-band__title">
            <h3>{t("devices.wall.editor.contentHeading")}</h3>
          </span>
          <WallImageImport
            baseUrl={baseUrl}
            onImported={(entry) => {
              setImported((current) =>
                [...current.filter((item) => item.source.id !== entry.source.id), entry].slice(-64),
              );
              setSourceKey(`image:${entry.source.id}`);
            }}
          />
        </header>
        <div className="device-setting-row projection-rule-picker">
          <Field label={t("devices.wall.editor.availableContentLabel")}>
            <Select value={sourceKey} onChange={(event) => setSourceKey(event.target.value)}>
              <option value="">{t("devices.wall.editor.selectSourcePlaceholder")}</option>
              {sources.map((entry) => (
                <option
                  key={`${entry.source.kind}:${entry.source.id}`}
                  value={`${entry.source.kind}:${entry.source.id}`}
                >
                  {entry.label} · {entry.status}
                </option>
              ))}
            </Select>
          </Field>
          <Button
            disabled={!source || layout.placements.length >= 256}
            onClick={() => {
              if (source) onChange(addWallPlacement(layout, source.source));
            }}
          >
            {t("devices.wall.editor.placeOnWallAction")}
          </Button>
        </div>
        {layout.placements.map((p) => {
          const update = (patch: Partial<typeof p>) =>
            onChange({
              ...layout,
              placements: layout.placements.map((entry) =>
                entry.placementId === p.placementId ? { ...entry, ...patch } : entry,
              ),
            });
          const listed = sources.find((s) => s.source.kind === p.source.kind && s.source.id === p.source.id);
          return (
            <Disclosure
              className="wall-row"
              key={p.placementId}
              defaultOpen
              title={
                <span className="wall-row-title" title={p.source.id}>
                  {p.source.kind} · {p.source.id}
                </span>
              }
            >
              {!listed && (
                <div className="loom-device-sheet__message">
                  <Notice tone="warning">{t("devices.wall.editor.missingSourceNotice")}</Notice>
                </div>
              )}
              {listed && p.source.kind === "live" && (
                <div className="loom-device-sheet__message" role="status">
                  <Badge tone="info">{listed.status}</Badge>
                </div>
              )}
              <div className="wall-editor__block">
                <WallGeometryFields
                  label={t("devices.wall.editor.placementRectLabel")}
                  rect={p.rect}
                  onChange={(rect) => update({ rect })}
                />
                <WallGeometryFields
                  label={t("devices.wall.editor.sourceCropLabel")}
                  rect={p.sourceCrop}
                  onChange={(sourceCrop) => update({ sourceCrop })}
                />
              </div>
              <div className="device-setting-row">
                <WallNumber
                  label={t("devices.wall.editor.zIndexLabel")}
                  value={p.zIndex}
                  integer
                  onChange={(zIndex) => update({ zIndex })}
                />
                <div className="wall-toolbar">
                  <Checkbox
                    label={t("devices.wall.editor.interactiveLabel")}
                    disabled={p.source.kind === "image"}
                    checked={p.interactive}
                    onChange={(event) => update({ interactive: event.target.checked })}
                  />
                  <Button
                    variant="quiet"
                    aria-label={tf("devices.wall.editor.removePlacementAriaLabel", { id: p.placementId })}
                    onClick={() =>
                      onChange({
                        ...layout,
                        placements: layout.placements.filter((entry) => entry.placementId !== p.placementId),
                      })
                    }
                  >
                    {t("devices.wall.editor.removeFromDraft")}
                  </Button>
                </div>
              </div>
            </Disclosure>
          );
        })}
      </section>
    </div>
  );
}
