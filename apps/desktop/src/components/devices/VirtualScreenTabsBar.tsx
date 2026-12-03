// Virtual screen tab strip and new-screen trigger inside the Devices & Virtual Screens workbench.
import { Button } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type { WallLayout, WallState } from "../../services/loomApi/wallTypes.ts";
import { randomId } from "../../services/randomId.ts";
import { pickNextVirtualScreenColor, themeForColor } from "../../services/virtualScreenGeometry.ts";

export function VirtualScreenTabsBar({
  allLayouts,
  activeWallId,
  catalogState,
  busy,
  onSelectPersisted,
  onCreateDraft,
}: {
  allLayouts: readonly WallLayout[];
  activeWallId: string | undefined;
  catalogState: WallState | null;
  busy: boolean;
  onSelectPersisted: (layout: WallLayout) => void;
  onCreateDraft: (layout: WallLayout) => void;
}) {
  const { t, tf } = useUiText();

  return (
    <div className="vs-wall-tabs" role="tablist" aria-label={t("devices.wall.selectWallNavAriaLabel")}>
      {allLayouts.map((item, idx) => {
        const isActive = item.wallId === activeWallId;
        const itemTheme = themeForColor(item.color, idx);
        const label = item.name?.trim() || tf("devices.virtualScreen.defaultName", { index: idx + 1 });
        return (
          <Button
            key={item.wallId}
            compact
            variant={isActive ? "secondary" : "quiet"}
            className="vs-wall-tab"
            aria-selected={isActive}
            style={isActive ? { borderColor: itemTheme.hex } : undefined}
            onClick={() => {
              if (isActive) return;
              const persistedMatch = catalogState?.layouts.find((l) => l.wallId === item.wallId);
              if (persistedMatch) onSelectPersisted(persistedMatch);
            }}
          >
            <span className="vs-color-dot" style={{ background: itemTheme.hex }} />
            <span>{label}</span>
          </Button>
        );
      })}
      <Button
        compact
        variant="quiet"
        aria-label={t("devices.virtualScreen.addTabAria")}
        disabled={!catalogState || busy || (catalogState?.layouts.length ?? 0) >= 64}
        onClick={() => {
          if (!catalogState) return;
          const nextIdx = allLayouts.length + 1;
          const nextColor = pickNextVirtualScreenColor(allLayouts);
          onCreateDraft({
            protocolVersion: "loom.wall.v1",
            wallId: `vhw-${randomId()}`,
            name: tf("devices.virtualScreen.defaultName", { index: nextIdx }),
            color: nextColor,
            revision: catalogState.revision + 1,
            bounds: { x: 0, y: 0, width: 1920, height: 1080 },
            tiles: [],
            placements: [],
          });
        }}
      >
        +
      </Button>
    </div>
  );
}
