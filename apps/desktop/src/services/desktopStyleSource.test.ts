import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import test from "node:test";

import { desktopStyleEntrySource, desktopStyleModules, desktopStyleSource } from "./desktopStyleSource.ts";

const expectedImportOrder = [
  "./styles/foundation.css",
  "./styles/shell.css",
  "./styles/workspace.css",
  "./styles/art-hub.css",
  "./styles/art-frameworks.css",
  "./styles/art-registry.css",
  "./styles/art-editing.css",
  "./styles/workflow-studio.css",
  "./styles/otter-canvas-controls.css",
  "./styles/otter-canvas-surface.css",
  "./styles/settings-shell.css",
  "./styles/account-workspace.css",
  "./styles/settings-shortcuts.css",
  "./styles/settings-panels.css",
  "./styles/settings-orch.css",
  "./styles/settings-capabilities.css",
  "./styles/devices.css",
  "./styles/walls.css",
  "./styles/virtual-screens.css",
  "./styles/virtual-screen-canvas.css",
  "./styles/responsive.css",
  "./styles/tooling-art.css",
  "./styles/tooling-dialogs.css",
  "./styles/theme-shell-art.css",
  "./styles/theme-otter-settings.css",
  "./styles/mcp-hub.css",
  "./styles/mcp-dialogs.css",
  "./styles/accessibility.css",
  "./styles/art-wizard.css",
] as const;

test("loads every owned desktop stylesheet exactly once in cascade order", () => {
  assert.deepEqual(
    desktopStyleModules.map(({ relativePath }) => relativePath),
    expectedImportOrder,
  );
  assert.deepEqual(
    [...readdirSync(new URL("../styles/", import.meta.url))].filter((name) => name.endsWith(".css")).sort(),
    expectedImportOrder.map((relativePath) => relativePath.slice("./styles/".length)).sort(),
  );
});

test("keeps the entry import-only and feature modules independently owned", () => {
  const entryWithoutComments = desktopStyleEntrySource
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/^@import\s+"[^"]+";\s*$/gm, "")
    .trim();
  assert.equal(entryWithoutComments, "");
  for (const { relativePath, source } of desktopStyleModules) {
    assert.match(source, /^\/\* Owns [^\n]+ \*\//, `${relativePath} is missing its ownership comment`);
    assert.doesNotMatch(source, /^[ \t]*@import\b/m, `${relativePath} must not own cascade ordering`);
  }
  assert.match(desktopStyleSource, /:root\s*\{/);
  assert.match(desktopStyleSource, /\.n-dialog\.loom-mcp-dialog\s*\{/);
});
