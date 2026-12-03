import assert from "node:assert/strict";
import test from "node:test";
import { withPlacement, type Watermark } from "./otterWatermarkDraft.ts";

test("switching to a badge can save even after a tile field was cleared", () => {
  const before: Watermark = { enabled: false, pattern: "Otter", position: 0, angle: -30, step: [240, 144], size: 32, opacity: 65, rgb: 0xffffff };
  const draft: Watermark = { ...before, enabled: true, angle: NaN, step: [1, 200] };
  assert.deepEqual(withPlacement(draft, before, 4), { ...before, enabled: true, position: 4, step: [240, 200] });
  assert.deepEqual(withPlacement(draft, before, 0), draft);
});
