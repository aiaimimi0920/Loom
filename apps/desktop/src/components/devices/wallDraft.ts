import {
  WALL_PROTOCOL_VERSION,
  type WallEndpoint,
  type WallLayout,
  type WallRect,
  type WallSource,
  type WallState,
} from "../../services/loomApi/wallTypes.ts";
import { randomId } from "../../services/randomId.ts";

export interface WallDraft {
  layout: WallLayout;
  baseRevision: number;
  persisted: boolean;
  dirty: boolean;
}

export function createWallDraft(
  revision: number,
  layout?: WallLayout,
  defaults?: { name?: string; color?: string },
): WallDraft {
  return {
    baseRevision: revision,
    persisted: Boolean(layout),
    dirty: !layout,
    layout: layout
      ? structuredClone(layout)
      : {
          protocolVersion: WALL_PROTOCOL_VERSION,
          wallId: `vhw-${randomId()}`,
          ...(defaults?.name ? { name: defaults.name } : {}),
          ...(defaults?.color ? { color: defaults.color } : {}),
          revision: revision + 1,
          bounds: { x: 0, y: 0, width: 1920, height: 1080 },
          tiles: [],
          placements: [],
        },
  };
}

export function draftAfterPresentation(
  draft: WallDraft | null,
  baseRevision: number,
  state: WallState,
): WallDraft | null {
  // Control mutations must not silently rebase unsaved or already-conflicted geometry.
  if (!draft?.persisted || draft.dirty || draft.baseRevision !== baseRevision) return draft;
  const layout = state.layouts.find((item) => item.wallId === draft.layout.wallId);
  return layout ? createWallDraft(state.revision, layout) : draft;
}

export function boundingWall(rects: WallRect[]): WallRect {
  const x = Math.min(...rects.map((r) => r.x));
  const y = Math.min(...rects.map((r) => r.y));
  return {
    x,
    y,
    width: Math.max(160, Math.max(...rects.map((r) => r.x + r.width)) - x),
    height: Math.max(120, Math.max(...rects.map((r) => r.y + r.height)) - y),
  };
}

export function addWallTile(
  layout: WallLayout,
  endpoint: WallEndpoint,
  dropWorld?: { x: number; y: number },
): WallLayout {
  if (layout.tiles.length >= 64) return layout;
  const sameEndpoint = layout.tiles.filter((t) => t.endpointId === endpoint.endpointId);
  // Prevent adding a second overlapping full-screen copy onto the exact same virtual screen.
  if (sameEndpoint.some((t) => !t.crop)) return layout;

  const width = endpoint.pixelSize.width;
  const height = endpoint.pixelSize.height;
  let x = layout.bounds.x;
  let y = layout.bounds.y;
  if (dropWorld) {
    x = Math.round(dropWorld.x - width / 2);
    y = Math.round(dropWorld.y - height / 2);
  } else if (layout.tiles.length > 0) {
    x = Math.max(...layout.tiles.map((t) => t.rect.x + t.rect.width));
    y = layout.tiles[0].rect.y;
  }
  const rect = { x, y, width, height };
  const tiles = [
    ...layout.tiles,
    { tileId: `tile-${randomId()}`, endpointId: endpoint.endpointId, rect, rotation: "deg0" as const },
  ];
  return { ...layout, tiles };
}

export function addWallPlacement(layout: WallLayout, source: WallSource): WallLayout {
  if (layout.placements.length >= 256) return layout;
  return {
    ...layout,
    placements: [
      ...layout.placements,
      {
        placementId: `placement-${randomId()}`,
        source: { ...source },
        rect: { ...layout.bounds },
        sourceCrop: { x: 0, y: 0, width: 1, height: 1 },
        zIndex: Math.min(2147483647, Math.max(-1, ...layout.placements.map((p) => p.zIndex)) + 1),
        interactive: false,
      },
    ],
  };
}

export function sortWallPlacements(layout: WallLayout) {
  return [...layout.placements].sort(
    (a, b) => a.zIndex - b.zIndex || (a.placementId < b.placementId ? -1 : a.placementId > b.placementId ? 1 : 0),
  );
}
