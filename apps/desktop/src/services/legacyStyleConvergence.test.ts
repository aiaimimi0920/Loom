import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { desktopStyleSource } from "./desktopStyleSource.ts";

const style = (name: string) => readFileSync(new URL(`../styles/${name}.css`, import.meta.url), "utf8");

test("retired workspace controls do not return through the old cascade owners", () => {
  assert.doesNotMatch(style("workspace"), /\.app-|\.hero-|\.status-pill|\.signal-button|\.glass-card/);
  assert.doesNotMatch(style("shell"), /\.ghost-button|\.signal-button|\.section-kicker|\.card-kicker/);
  assert.doesNotMatch(style("art-frameworks"), /\.icon-button|\.danger-button|\.flow-strip|\.terminal-list/);
  assert.doesNotMatch(style("workflow-studio"), /\.studio-|\.field-label|\.palette-art|\.method-chip/);
  assert.doesNotMatch(style("settings-shell") + style("settings-shortcuts"), /\.studio-input|\.ghost-button/);
});

test("unused canvas inspector skins cannot override the actual graph facilities", () => {
  assert.doesNotMatch(desktopStyleSource, /\.otter-canvas-(?:inspector|result-picker|metrics|empty|warning)\b/);
  assert.doesNotMatch(desktopStyleSource, /\.advanced-technical-information\b/);
  const graph = style("otter-canvas-surface");
  assert.match(graph, /\.otter-canvas-node\s*\{[^}]*position: absolute;/);
  assert.match(graph, /\.otter-canvas-node--art\s*\{[^}]*--loom-theme-secondary/);
  assert.match(
    graph,
    /\.otter-canvas-edges path\.otter-canvas-edge--active\s*\{[^}]*stroke: var\(--loom-theme-accent\);/,
  );
});

test("workspace and framework layout remain application responsibilities", () => {
  assert.match(style("workspace"), /\.workspace-scroll\s*\{[^}]*overflow: auto;/);
  assert.match(
    style("workspace"),
    /\.card-grid\s*\{[^}]*grid-template-columns: repeat\(auto-fit, minmax\(220px, 1fr\)\);/,
  );
  assert.match(style("art-frameworks"), /\.loom-framework-dialog__table > \.n-table-scroll\s*\{[^}]*min-height: 0;/);
});
