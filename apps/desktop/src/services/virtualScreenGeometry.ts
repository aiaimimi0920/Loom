// Pure geometry, per-wall color assignment, cross-wall physical claims, and single-line seam snapping.
import type { WallEndpoint, WallLayout, WallRect, WallTile } from "./loomApi/wallTypes.ts";

export interface VirtualScreenTheme {
  readonly hex: string;
  readonly fill: string;
  readonly soft: string;
  readonly text: string;
}

export const PHYSICAL_SCREEN_COLOR = "#0ea5e9";

export const VIRTUAL_SCREEN_PALETTE: readonly VirtualScreenTheme[] = [
  { hex: "#f59e0b", fill: "rgba(245, 158, 11, 0.28)", soft: "rgba(245, 158, 11, 0.14)", text: "#141414" },
  { hex: "#a855f7", fill: "rgba(168, 85, 247, 0.28)", soft: "rgba(168, 85, 247, 0.14)", text: "#ffffff" },
  { hex: "#10b981", fill: "rgba(16, 185, 129, 0.28)", soft: "rgba(16, 185, 129, 0.14)", text: "#091912" },
  { hex: "#f43f5e", fill: "rgba(244, 63, 94, 0.28)", soft: "rgba(244, 63, 94, 0.14)", text: "#ffffff" },
  { hex: "#eab308", fill: "rgba(234, 179, 8, 0.28)", soft: "rgba(234, 179, 8, 0.14)", text: "#141414" },
  { hex: "#ec4899", fill: "rgba(236, 72, 153, 0.28)", soft: "rgba(236, 72, 153, 0.14)", text: "#ffffff" },
] as const;

export function themeForColor(color: string | undefined, fallbackIndex = 0): VirtualScreenTheme {
  const normalized = color?.toLowerCase();
  const matched = normalized
    ? VIRTUAL_SCREEN_PALETTE.find((entry) => entry.hex.toLowerCase() === normalized)
    : undefined;
  if (matched) return matched;
  if (color && /^#[0-9A-Fa-f]{6}$/.test(color)) {
    return { hex: color, fill: `${color}47`, soft: `${color}24`, text: "#ffffff" };
  }
  return VIRTUAL_SCREEN_PALETTE[Math.abs(fallbackIndex) % VIRTUAL_SCREEN_PALETTE.length];
}

export function pickNextVirtualScreenColor(layouts: readonly WallLayout[]): string {
  const used = new Set(layouts.map((item, idx) => themeForColor(item.color, idx).hex.toLowerCase()));
  for (const entry of VIRTUAL_SCREEN_PALETTE) {
    if (!used.has(entry.hex.toLowerCase())) return entry.hex;
  }
  return VIRTUAL_SCREEN_PALETTE[layouts.length % VIRTUAL_SCREEN_PALETTE.length].hex;
}

export function normalizedTileCrop(tile: WallTile): WallRect {
  return tile.crop ?? { x: 0, y: 0, width: 1, height: 1 };
}

export function isTileCropped(tile: WallTile): boolean {
  if (!tile.crop) return false;
  return (
    Math.abs(tile.crop.x) > 1e-4 ||
    Math.abs(tile.crop.y) > 1e-4 ||
    Math.abs(tile.crop.width - 1) > 1e-4 ||
    Math.abs(tile.crop.height - 1) > 1e-4
  );
}

export function tilePixelCrop(tile: WallTile, endpoint: WallEndpoint | undefined): WallRect {
  const width = endpoint?.pixelSize.width ?? Math.max(1, Math.round(tile.rect.width));
  const height = endpoint?.pixelSize.height ?? Math.max(1, Math.round(tile.rect.height));
  const norm = normalizedTileCrop(tile);
  const x = Math.round(norm.x * width);
  const y = Math.round(norm.y * height);
  const right = Math.round((norm.x + norm.width) * width);
  const bottom = Math.round((norm.y + norm.height) * height);
  return {
    x: Math.max(0, Math.min(width - 1, x)),
    y: Math.max(0, Math.min(height - 1, y)),
    width: Math.max(1, Math.min(width - x, right - x)),
    height: Math.max(1, Math.min(height - y, bottom - y)),
  };
}

export function pixelCropToNormalized(pixelCrop: WallRect, endpoint: WallEndpoint | undefined): WallRect | undefined {
  if (!endpoint) return undefined;
  const fullW = endpoint.pixelSize.width;
  const fullH = endpoint.pixelSize.height;
  const x = Math.max(0, Math.min(fullW - 1, Math.round(pixelCrop.x)));
  const y = Math.max(0, Math.min(fullH - 1, Math.round(pixelCrop.y)));
  const w = Math.max(1, Math.min(fullW - x, Math.round(pixelCrop.width)));
  const h = Math.max(1, Math.min(fullH - y, Math.round(pixelCrop.height)));
  if (x === 0 && y === 0 && w === fullW && h === fullH) return undefined;
  return { x: x / fullW, y: y / fullH, width: w / fullW, height: h / fullH };
}

export interface PhysicalScreenClaim {
  wallId: string;
  wallName: string;
  theme: VirtualScreenTheme;
  /** Physical pixel coordinates [px, py, pw, ph] within the endpoint. */
  pixelRect: WallRect;
  /** Normalized [0, 1] coordinates within the endpoint. */
  normRect: WallRect;
}

export function computePhysicalScreenClaims(
  endpoint: WallEndpoint,
  layouts: readonly WallLayout[],
  excludeWallId?: string,
): PhysicalScreenClaim[] {
  const claims: PhysicalScreenClaim[] = [];
  layouts.forEach((layout, index) => {
    if (excludeWallId && layout.wallId === excludeWallId) return;
    const theme = themeForColor(layout.color, index);
    const wallName = layout.name?.trim() || layout.wallId;
    for (const tile of layout.tiles) {
      if (tile.endpointId !== endpoint.endpointId || tile.rect.width <= 0 || tile.rect.height <= 0) continue;
      const ix0 = Math.max(tile.rect.x, layout.bounds.x);
      const iy0 = Math.max(tile.rect.y, layout.bounds.y);
      const ix1 = Math.min(tile.rect.x + tile.rect.width, layout.bounds.x + layout.bounds.width);
      const iy1 = Math.min(tile.rect.y + tile.rect.height, layout.bounds.y + layout.bounds.height);
      if (ix1 <= ix0 || iy1 <= iy0) continue;

      const norm = normalizedTileCrop(tile);
      const nx = norm.x + ((ix0 - tile.rect.x) / tile.rect.width) * norm.width;
      const ny = norm.y + ((iy0 - tile.rect.y) / tile.rect.height) * norm.height;
      const nw = ((ix1 - ix0) / tile.rect.width) * norm.width;
      const nh = ((iy1 - iy0) / tile.rect.height) * norm.height;
      if (nw <= 0 || nh <= 0) continue;

      const x0 = Math.round(nx * endpoint.pixelSize.width);
      const y0 = Math.round(ny * endpoint.pixelSize.height);
      const x1 = Math.round((nx + nw) * endpoint.pixelSize.width);
      const y1 = Math.round((ny + nh) * endpoint.pixelSize.height);
      if (x1 <= x0 || y1 <= y0) continue;
      claims.push({
        wallId: layout.wallId,
        wallName,
        theme,
        pixelRect: { x: x0, y: y0, width: x1 - x0, height: y1 - y0 },
        normRect: { x: nx, y: ny, width: nw, height: nh },
      });
    }
  });
  return claims;
}

/** Projects a physical screen claim into world coordinates relative to a specific tile's placement. */
export function projectClaimToTileWorld(
  claim: PhysicalScreenClaim,
  tile: WallTile,
): WallRect {
  const norm = normalizedTileCrop(tile);
  const scaleX = tile.rect.width / norm.width;
  const scaleY = tile.rect.height / norm.height;
  const origX = tile.rect.x - norm.x * scaleX;
  const origY = tile.rect.y - norm.y * scaleY;
  const x0 = Math.round(origX + claim.normRect.x * scaleX);
  const y0 = Math.round(origY + claim.normRect.y * scaleY);
  const x1 = Math.round(origX + (claim.normRect.x + claim.normRect.width) * scaleX);
  const y1 = Math.round(origY + (claim.normRect.y + claim.normRect.height) * scaleY);
  return { x: x0, y: y0, width: Math.max(1, x1 - x0), height: Math.max(1, y1 - y0) };
}

/**
 * Projects a world rectangle to integer screen pixels by rounding both edges,
 * guaranteeing that two abutting world rects (x+w === next.x) share the exact
 * same integer pixel seam with zero 1px gap or overlap at any zoom factor.
 */
export function projectWorldRectToScreen(
  rect: WallRect,
  camera: { scale: number; tx: number; ty: number },
): { left: number; top: number; width: number; height: number; right: number; bottom: number } {
  const left = Math.round(rect.x * camera.scale + camera.tx);
  const right = Math.round((rect.x + rect.width) * camera.scale + camera.tx);
  const top = Math.round(rect.y * camera.scale + camera.ty);
  const bottom = Math.round((rect.y + rect.height) * camera.scale + camera.ty);
  return {
    left,
    top,
    right,
    bottom,
    width: Math.max(1, right - left),
    height: Math.max(1, bottom - top),
  };
}

export interface SnapCandidates {
  xs: number[];
  ys: number[];
}

export function collectPartitionSnapCandidates(
  activeLayout: WallLayout,
  allLayouts: readonly WallLayout[],
  endpointsById: ReadonlyMap<string, WallEndpoint>,
  excludeTileId?: string,
): SnapCandidates {
  const xs = new Set<number>();
  const ys = new Set<number>();
  for (const tile of activeLayout.tiles) {
    if (excludeTileId && tile.tileId === excludeTileId) continue;
    xs.add(tile.rect.x);
    xs.add(tile.rect.x + tile.rect.width);
    ys.add(tile.rect.y);
    ys.add(tile.rect.y + tile.rect.height);

    const endpoint = endpointsById.get(tile.endpointId);
    if (!endpoint) continue;
    const claims = computePhysicalScreenClaims(endpoint, allLayouts, activeLayout.wallId);
    for (const claim of claims) {
      const worldClaim = projectClaimToTileWorld(claim, tile);
      xs.add(worldClaim.x);
      xs.add(worldClaim.x + worldClaim.width);
      ys.add(worldClaim.y);
      ys.add(worldClaim.y + worldClaim.height);
    }
  }
  return { xs: [...xs], ys: [...ys] };
}

export function snapCoordinate(
  raw: number,
  candidates: readonly number[],
  threshold: number,
): { value: number; guide: number | null } {
  let best: number | null = null;
  let bestDist = threshold + 1e-6;
  for (const candidate of candidates) {
    const dist = Math.abs(raw - candidate);
    if (dist <= bestDist) {
      bestDist = dist;
      best = candidate;
    }
  }
  if (best !== null) return { value: best, guide: best };
  return { value: Math.round(raw), guide: null };
}
