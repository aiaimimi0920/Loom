import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { desktopStyleSource as styleSource } from "./desktopStyleSource.ts";

const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
const otterCanvasThumbnailSource = readFileSync(
  new URL("../components/otter/OtterCanvasThumbnail.tsx", import.meta.url),
  "utf8",
);
const otterCanvasToolbarSource = readFileSync(
  new URL("../components/otter/OtterCanvasToolbar.tsx", import.meta.url),
  "utf8",
);
const otterCanvasSurfaceSource = readFileSync(
  new URL("../components/otter/OtterCanvasSurface.tsx", import.meta.url),
  "utf8",
);
const otterCanvasSource = `${otterCanvasThumbnailSource}\n${otterCanvasToolbarSource}\n${otterCanvasSurfaceSource}`;

test("removes the standalone workflow workbench and its navigation entry points", () => {
  assert.doesNotMatch(appSource, /id: "workflows"/);
  assert.doesNotMatch(appSource, /workflowWorkbench/i);
  assert.doesNotMatch(appSource, /function WorkflowStudioPanel/);
  assert.doesNotMatch(appSource, /activeSection === "workflows"/);
  assert.doesNotMatch(otterCanvasSource, /openVisualWorkflow/i);
});

test("keeps save workflow in the compact toolbar controls while zoom lives on the canvas HUD", () => {
  assert.match(
    otterCanvasToolbarSource,
    /<div className="otter-canvas-toolbar__controls">[\s\S]*?otter-canvas-save-workflow/,
  );
  assert.match(styleSource, /\.otter-canvas-toolbar__controls \{[\s\S]*?position: relative;[\s\S]*?margin-left: auto;/);
  assert.match(styleSource, /\.otter-canvas-save-workflow \{[\s\S]*?min-width: 96px;/);
});

test("keeps Otter zoom HUD readable while preserving the fixed dark full-bleed canvas", () => {
  assert.match(otterCanvasSurfaceSource, /className="otter-canvas-hud"/);
  assert.match(otterCanvasSurfaceSource, /className="otter-canvas-zoom__value"/);
  assert.match(otterCanvasSurfaceSource, /\{Math\.round\(scale \* 100\)\}%/);
  assert.match(otterCanvasSurfaceSource, /aria-pressed=\{showMinimap\}/);
  assert.match(otterCanvasToolbarSource, /from "@neuro\/ui"/);
  assert.match(styleSource, /\.otter-canvas-zoom__value \{[\s\S]*?font-variant-numeric: tabular-nums;/);
  assert.doesNotMatch(styleSource, /\.otter-canvas-zoom__slider(?:::|:focus|\s*\{)/);
  assert.match(
    styleSource,
    /\.otter-canvas-surface \{[\s\S]*?linear-gradient\(180deg, #080b10, #0b0f16\);/,
  );
  assert.match(styleSource, /\.otter-canvas-surface \{[\s\S]*?color-scheme: dark;/);
  assert.doesNotMatch(styleSource, /:root\[data-loom-theme="light"\] \.otter-canvas-surface/);
});

test("serializes desktop snapshot refreshes and does not subscribe an offline instance to Otter Bridge", () => {
  assert.match(appSource, /const snapshotSingleFlight = useRef\(createSingleFlightGate\(\)\);/);
  assert.match(appSource, /await refreshSharedSnapshot\(\{/);
  assert.match(appSource, /flight: snapshotSingleFlight\.current,/);
  assert.match(appSource, /latest: snapshotRequestGate\.current,/);
  assert.match(appSource, /signal: abortSignal,/);
  assert.match(
    appSource,
    /snapshot\.connectionState !== "online"[\s\S]*?startOtterBridgeWorkflowSync\(\{[\s\S]*?snapshot\.connectionState\]\);/,
  );
  assert.doesNotMatch(appSource, /void refresh\(\);\s*void startLocalService\(\);/);
  assert.match(appSource, /otterCanvasRefreshTrigger === null \|\| activeSection !== "otter-bridge"/);
});
