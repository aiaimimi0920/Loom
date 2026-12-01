// Modal dialog for virtual-screen presentation controls (freeze/blackout/resume) and test content placements.
import { useState } from "react";
import { Badge, Button, Checkbox, Dialog, Disclosure, Field, Notice, Select } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { layoutImageSources } from "../../services/loomApi/wallSources.ts";
import type {
  WallLayout,
  WallPresentationMode,
  WallSourceOption,
  WallState,
} from "../../services/loomApi/wallTypes.ts";
import { addWallPlacement } from "./wallDraft.ts";
import { WallGeometryFields, WallNumber } from "./WallGeometryFields.tsx";
import { WallImageImport } from "./WallImageImport.tsx";
import { WallPresentationControls } from "./WallPresentationControls.tsx";

export function WallContentControlDialog({
  open,
  onOpenChange,
  baseUrl,
  online,
  busy,
  state,
  layout,
  persisted,
  sources: inventory,
  sourcesLoading,
  onRefreshSources,
  onPresent,
  onChange,
  resolveReturnFocus,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  baseUrl: string;
  online: boolean;
  busy: boolean;
  state: WallState | null;
  layout: WallLayout;
  persisted: boolean;
  sources: WallSourceOption[];
  sourcesLoading: boolean;
  onRefreshSources: () => void;
  onPresent: (wallId: string, mode: WallPresentationMode) => Promise<void>;
  onChange: (layout: WallLayout) => void;
  resolveReturnFocus?: (target: HTMLElement | null) => HTMLElement | null;
}) {
  const { t, tf } = useUiText();
  const [sourceKey, setSourceKey] = useState("");
  const [imported, setImported] = useState<WallSourceOption[]>([]);

  if (!open) return null;

  const sources = [
    ...new Map(
      [...layoutImageSources([...(state?.layouts ?? []), layout]), ...inventory, ...imported].map((entry) => [
        `${entry.source.kind}:${entry.source.id}`,
        entry,
      ]),
    ).values(),
  ];
  const selectedSource = sources.find((entry) => `${entry.source.kind}:${entry.source.id}` === sourceKey);

  return (
    <Dialog
      open
      title={t("devices.virtualScreen.displayAndSources")}
      description={layout.name ?? layout.wallId}
      className="loom-device-dialog"
      busy={busy}
      resolveReturnFocus={resolveReturnFocus}
      onOpenChange={onOpenChange}
    >
      <div className="vs-content-dialog">
        {state && persisted ? (
          <WallPresentationControls
            state={state}
            wallId={layout.wallId}
            disabled={busy || !online}
            onMode={onPresent}
          />
        ) : null}

        <section className="vs-content-dialog__sources" aria-label={t("devices.wall.editor.placeContentAriaLabel")}>
          <header className="settings-group-band">
            <span className="settings-group-band__title">
              <strong>{t("devices.wall.editor.contentHeading")}</strong>
            </span>
            <div className="wall-toolbar">
              <Button
                compact
                variant="quiet"
                loading={sourcesLoading}
                disabled={!online || sourcesLoading}
                onClick={onRefreshSources}
              >
                {t("devices.wall.refreshSourcesAction")}
              </Button>
              <WallImageImport
                baseUrl={baseUrl}
                onImported={(entry) => {
                  setImported((current) =>
                    [...current.filter((item) => item.source.id !== entry.source.id), entry].slice(-64),
                  );
                  setSourceKey(`image:${entry.source.id}`);
                }}
              />
            </div>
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
              compact
              disabled={!selectedSource || layout.placements.length >= 256}
              onClick={() => {
                if (selectedSource) onChange(addWallPlacement(layout, selectedSource.source));
              }}
            >
              {t("devices.wall.editor.placeOnWallAction")}
            </Button>
          </div>

          {layout.placements.map((placement) => {
            const update = (patch: Partial<typeof placement>) =>
              onChange({
                ...layout,
                placements: layout.placements.map((entry) =>
                  entry.placementId === placement.placementId ? { ...entry, ...patch } : entry,
                ),
              });
            const listed = sources.find(
              (item) => item.source.kind === placement.source.kind && item.source.id === placement.source.id,
            );
            return (
              <Disclosure
                className="wall-row"
                key={placement.placementId}
                defaultOpen
                title={
                  <span className="wall-row-title" title={placement.source.id}>
                    {placement.source.kind} · {placement.source.id}
                  </span>
                }
              >
                {!listed ? (
                  <div className="loom-device-sheet__message">
                    <Notice tone="warning">{t("devices.wall.editor.missingSourceNotice")}</Notice>
                  </div>
                ) : listed && placement.source.kind === "live" ? (
                  <div className="loom-device-sheet__message" role="status">
                    <Badge tone="info">{listed.status}</Badge>
                  </div>
                ) : null}
                <div className="wall-editor__block">
                  <WallGeometryFields
                    label={t("devices.wall.editor.placementRectLabel")}
                    rect={placement.rect}
                    onChange={(rect) => update({ rect })}
                  />
                  <WallGeometryFields
                    label={t("devices.wall.editor.sourceCropLabel")}
                    rect={placement.sourceCrop}
                    onChange={(sourceCrop) => update({ sourceCrop })}
                  />
                </div>
                <div className="device-setting-row">
                  <WallNumber
                    label={t("devices.wall.editor.zIndexLabel")}
                    value={placement.zIndex}
                    integer
                    onChange={(zIndex) => update({ zIndex })}
                  />
                  <div className="wall-toolbar">
                    <Checkbox
                      label={t("devices.wall.editor.interactiveLabel")}
                      disabled={placement.source.kind === "image"}
                      checked={placement.interactive}
                      onChange={(event) => update({ interactive: event.target.checked })}
                    />
                    <Button
                      compact
                      variant="quiet"
                      aria-label={tf("devices.wall.editor.removePlacementAriaLabel", { id: placement.placementId })}
                      onClick={() =>
                        onChange({
                          ...layout,
                          placements: layout.placements.filter((entry) => entry.placementId !== placement.placementId),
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

        <div className="loom-device-dialog__actions">
          <Button compact variant="secondary" onClick={() => onOpenChange(false)}>
            {t("devices.wall.closeEditorAction")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
