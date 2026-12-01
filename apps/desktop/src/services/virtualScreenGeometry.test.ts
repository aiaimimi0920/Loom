import assert from "node:assert/strict";
import test from "node:test";
import { WALL_PROTOCOL_VERSION, type WallEndpoint, type WallLayout } from "./loomApi/wallTypes.ts";
import {
  collectPartitionSnapCandidates,
  computePhysicalScreenClaims,
  pickNextVirtualScreenColor,
  pixelCropToNormalized,
  projectClaimToTileWorld,
  projectWorldRectToScreen,
  snapCoordinate,
  tilePixelCrop,
} from "./virtualScreenGeometry.ts";

const endpointA: WallEndpoint = {
  protocolVersion: WALL_PROTOCOL_VERSION,
  endpointId: "ep-a",
  deviceId: "dev-1",
  outputId: "out-1",
  pixelSize: { width: 3840, height: 2160 },
  renderModes: ["image"],
  inputCapabilities: [],
};

test("abutting world rectangles project to one exact shared screen-pixel seam across arbitrary zoom factors", () => {
  const leftRect = { x: 0, y: 0, width: 1920, height: 1080 };
  const rightRect = { x: 1920, y: 0, width: 1920, height: 1080 };
  const bottomRect = { x: 0, y: 1080, width: 3840, height: 1080 };

  for (const scale of [0.073, 0.1137, 0.1666667, 0.219, 0.3333]) {
    const cam = { scale, tx: 37, ty: 53 };
    const pLeft = projectWorldRectToScreen(leftRect, cam);
    const pRight = projectWorldRectToScreen(rightRect, cam);
    const pBottom = projectWorldRectToScreen(bottomRect, cam);
    assert.equal(pLeft.left + pLeft.width, pRight.left, `horizontal seam mismatch at scale ${scale}`);
    assert.equal(pLeft.top + pLeft.height, pBottom.top, `vertical seam mismatch at scale ${scale}`);
  }
});

test("cross-wall physical screen claims and partition snapping produce zero-gap, zero-overlap boundaries", () => {
  const wall1: WallLayout = {
    protocolVersion: WALL_PROTOCOL_VERSION,
    wallId: "vhw-1",
    name: "Virtual Screen 1",
    color: "#f59e0b",
    revision: 1,
    bounds: { x: 1920, y: 0, width: 1920, height: 1080 },
    tiles: [
      {
        tileId: "t1",
        endpointId: "ep-a",
        rect: { x: 0, y: 0, width: 3840, height: 2160 },
        rotation: "deg0",
      },
    ],
    placements: [],
  };

  const wall2: WallLayout = {
    protocolVersion: WALL_PROTOCOL_VERSION,
    wallId: "vhw-2",
    name: "Virtual Screen 2",
    color: pickNextVirtualScreenColor([wall1]),
    revision: 2,
    bounds: { x: 0, y: 0, width: 1900, height: 1080 },
    tiles: [
      {
        tileId: "t2",
        endpointId: "ep-a",
        rect: { x: 100, y: 50, width: 3840, height: 2160 },
        rotation: "deg0",
      },
    ],
    placements: [],
  };

  assert.equal(wall2.color, "#a855f7");
  const claims = computePhysicalScreenClaims(endpointA, [wall1, wall2], "vhw-2");
  assert.equal(claims.length, 1);
  assert.deepEqual(claims[0].pixelRect, { x: 1920, y: 0, width: 1920, height: 1080 });

  const projected = projectClaimToTileWorld(claims[0], wall2.tiles[0]);
  assert.deepEqual(projected, { x: 2020, y: 50, width: 1920, height: 1080 });

  const candidates = collectPartitionSnapCandidates(wall2, [wall1, wall2], new Map([["ep-a", endpointA]]));
  assert.ok(candidates.xs.includes(2020));
  assert.ok(candidates.ys.includes(1130));

  const snappedRight = snapCoordinate(2012, candidates.xs, 20);
  assert.equal(snappedRight.value, 2020);
  assert.equal(snappedRight.guide, 2020);
});

test("pixel crop round-trips cleanly and omits full-screen identity crop", () => {
  assert.equal(pixelCropToNormalized({ x: 0, y: 0, width: 3840, height: 2160 }, endpointA), undefined);
  const rightHalf = pixelCropToNormalized({ x: 1920, y: 0, width: 1920, height: 2160 }, endpointA);
  assert.deepEqual(rightHalf, { x: 0.5, y: 0, width: 0.5, height: 1 });
  assert.deepEqual(
    tilePixelCrop(
      { tileId: "t", endpointId: "ep-a", rect: { x: 0, y: 0, width: 1920, height: 2160 }, crop: rightHalf, rotation: "deg0" },
      endpointA,
    ),
    { x: 1920, y: 0, width: 1920, height: 2160 },
  );
});
