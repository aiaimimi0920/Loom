import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";
import { uiTextFor } from "../i18n/index.ts";
import { desktopStyleSource } from "./desktopStyleSource.ts";

const read = (name: string) => readFileSync(new URL(`../components/otter/${name}.tsx`, import.meta.url), "utf8");
const toolbar = read("OtterCanvasToolbar");
const surface = read("OtterCanvasSurface");
const paramsDialog = read("OtterCanvasParamsDialog");
const exposure = read("OtterCanvasParamExposure");
const rename = read("OtterCanvasRenameDialog");
const thumbnail = read("OtterCanvasThumbnail");
const css = readFileSync(new URL("../styles/otter-canvas-controls.css", import.meta.url), "utf8");

test("renames Otter Sync navigation to concise Canvas label across English and Simplified Chinese", () => {
  assert.equal(uiTextFor("en", "shell.nav.otterSync"), "Canvas");
  assert.equal(uiTextFor("zh-Hans", "shell.nav.otterSync"), "\u753b\u5e03");
});

test("canvas peripheral controls consume standard Neuro primitives and retire bottom clutter panels", () => {
  for (const source of [toolbar, surface, paramsDialog, exposure, rename]) {
    assert.match(source, /from "@neuro\/ui"/);
    assert.doesNotMatch(source, /<(?:input|select|button)\b|ghost-button|signal-button|success-text|error-text/);
  }
  assert.equal(
    existsSync(new URL("../components/otter/OtterCanvasNodeProperties.tsx", import.meta.url)),
    false,
  );
  assert.equal(
    existsSync(new URL("../components/otter/OtterCanvasWorkflowInterface.tsx", import.meta.url)),
    false,
  );
  assert.match(paramsDialog, /<Dialog[\s\S]*?className="otter-canvas-params-dialog"/);
  assert.match(css, /\.otter-canvas-surface \{[\s\S]*?isolation: isolate/);
});

test("single-line studio toolbar exposes live save and saved-workflow actions without stacked field labels", () => {
  assert.doesNotMatch(toolbar, /<Field\b|<Range\b/);
  assert.match(toolbar, /aria-label=\{t\("otter\.toolbar\.workflowLabel"\)\}/);
  assert.match(toolbar, /aria-label=\{t\("otter\.toolbar\.targetLabel"\)\}/);
  assert.match(toolbar, /<optgroup label=\{t\("otter\.toolbar\.devicesGroup"\)\}>/);
  assert.match(toolbar, /<optgroup label=\{t\("otter\.toolbar\.desktopsGroup"\)\}>/);
  assert.match(css, /\.otter-canvas-toolbar__source\s*\{[\s\S]*?flex:\s*1 1 auto;[\s\S]*?flex-wrap:\s*nowrap;/);
  assert.match(
    toolbar,
    /<div className="otter-canvas-toolbar__controls">\s*\{isLive \? \([\s\S]*?className="otter-canvas-save-workflow"/,
  );
  assert.match(css, /\.otter-canvas-toolbar__controls \{[^}]*position: relative;[^}]*margin-left: auto;/);
  assert.match(css, /\.otter-canvas-save-workflow \{[^}]*min-width: 96px;/);
  assert.match(toolbar, /loading=\{saving\}/);
  assert.match(toolbar, /t\("otter\.canvas\.saveWorkflow"\)/);
  assert.match(toolbar, /\{resolvedSaveLabel\}\s*<\/Button>/);
  assert.match(toolbar, /loading=\{workflowBusyAction === "desktop"\}/);
  assert.match(toolbar, /loading=\{workflowBusyAction === "art"\}/);
  assert.doesNotMatch(toolbar + surface, /saving\.\.\.|adding\.\.\.|processing\.\.\.|hideMinimap/i);
});

test("floating canvas HUD owns zoom step, fit reset, and minimap toggle", () => {
  assert.match(surface, /className="otter-canvas-hud"/);
  assert.match(surface, /aria-label=\{t\("otter\.toolbar\.zoomOut"\)\}/);
  assert.match(surface, /aria-label=\{t\("otter\.toolbar\.zoomIn"\)\}/);
  assert.match(surface, /className="otter-canvas-zoom__value"[\s\S]*?\{Math\.round\(scale \* 100\)\}%\s*<\/Button>/);
  assert.match(surface, /aria-pressed=\{showMinimap\}[\s\S]*?>\s*\{t\("otter\.toolbar\.minimap"\)\}\s*<\/Button>/);
});

test("canvas clips overflow and stays dark regardless of the shell theme", () => {
  assert.match(css, /\.otter-canvas-surface \{[^}]*overflow: hidden;[^}]*linear-gradient\(180deg, #080b10, #0b0f16\);/);
  assert.match(desktopStyleSource, /\.otter-canvas-surface \{[^}]*color-scheme: dark;/);
  assert.doesNotMatch(desktopStyleSource, /:root\[data-loom-theme="light"\] \.otter-canvas-surface/);
  assert.match(css, /\.otter-canvas-zoom__value \{[^}]*font-variant-numeric: tabular-nums;/);
});

test("exposure flags preserve keyed constant editors and exact parameter value semantics", () => {
  assert.match(exposure, /key=\{row\.key\}/);
  assert.match(exposure, /const value = values\[row\.key\] \?\? ""/);
  assert.match(exposure, /checked=\{isExposed\}/);
  assert.match(exposure, /onExposureChange\(row\.key, event\.target\.checked\)/);
  assert.equal((exposure.match(/disabled=\{isExposed\}/g) || []).length, 3);
  assert.match(exposure, /value=\{value \|\| "false"\}/);
  assert.match(exposure, /min=\{row\.param\.min\}\s+max=\{row\.param\.max\}/);
  assert.match(exposure, /row\.param\.step \?\? \(uiType === "int" \? 1 : undefined\)/);
  assert.equal((exposure.match(/onValueChange\(row\.key, event\.target\.value\)/g) || []).length, 3);
  assert.doesNotMatch(exposure, /\{!isExposed/);
});

test("rename delegates modal lifetime and only submits a nonempty idle form", () => {
  assert.match(rename, /<Dialog\s+title=\{t\("otter\.rename\.title"\)\}/);
  assert.match(rename, /busy=\{busy\}/);
  assert.match(rename, /initialFocusRef=\{inputRef\}/);
  assert.match(rename, /if \(!busy && value\.trim\(\)\) onSubmit\(\)/);
  assert.match(rename, /type="submit"/);
  assert.doesNotMatch(rename, /addEventListener|keydown|setTimeout|previousFocus|body\.style|createPortal|onKeyDown/);
});

test("canvas peripheral CSS cannot restyle standard choices, fields, slider or modal", () => {
  assert.doesNotMatch(css, /\.otter-canvas-(?:param-expose__toggle|workflow-delete)/);
  assert.doesNotMatch(css, /accent-color|\.otter-canvas-param-expose__value:disabled/);
  assert.match(css, /\.otter-canvas-param-expose__row\s*\{[\s\S]*?minmax\(0, 1fr\) minmax\(0, 1fr\)/);
  assert.match(css, /@media \(max-width: 700px\)/);
  assert.doesNotMatch(
    desktopStyleSource,
    /\.otter-canvas-zoom__slider(?:::|:focus|\s*\{|:)|\.otter-canvas-zoom input\[type=["']range["']\]|\.otter-canvas-minimap-toggle/,
  );
  assert.doesNotMatch(desktopStyleSource, /\.otter-canvas-rename-(?:dialog|backdrop)/);
  assert.match(css, /\.otter-canvas-zoom__value\s*\{[^}]*color: var\(--loom-theme-text\)/);
});

test("workflow deletion restores focus after commit and explicit selection cancels that intent", () => {
  assert.match(toolbar, /if \(workflowBusy \|\| !focusAfterDelete\.current\) return/);
  assert.match(toolbar, /if \(isLive\) workflowSelect\.current\?\.focus\(\)/);
  assert.match(toolbar, /focusAfterDelete\.current = false;\s*onWorkflowChange\(event\.target\.value\)/);
  assert.match(toolbar, /focusAfterDelete\.current = true;\s*onDelete\(\)/);
  assert.doesNotMatch(toolbar, /setTimeout|addEventListener/);
});

test("parent canvas errors only appear on the default live target without a snapshot", () => {
  assert.match(thumbnail, /showOfflineNotice = isLive && liveTarget\.isDefaultTarget && Boolean\(error && !snapshot\)/);
  assert.match(thumbnail, /showOfflineNotice \? <Notice tone="danger">\{error\}<\/Notice> : null/);
  assert.doesNotMatch(thumbnail, /error-text/);
  assert.match(css, /\.otter-canvas-thumbnail > \.n-notice\s*\{[^}]*overflow-wrap: anywhere/);
});

test("optional tools use stable empty metadata instead of causing parameter-effect update loops", () => {
  assert.match(thumbnail, /const EMPTY_TOOLS: LoomToolDefinition\[\] = \[\]/);
  assert.match(thumbnail, /tools = EMPTY_TOOLS/);
  assert.doesNotMatch(thumbnail, /tools = \[\]/);
});
