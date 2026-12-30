// npm run test:account-browser -- canvas-nodes. Isolate node layout from SVG,
// previews and minimap. Flush browser layout, not just the React commit.
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { OtterCanvasNodeLayer } from "../src/components/otter/OtterCanvasNode";
import { setLanguage, uiTextFor } from "../src/i18n/index";
import { viewportLayout } from "../src/services/otterCanvas/layout";
import { canvasGrid } from "./canvas-grid";
import "../src/styles/otter-canvas-surface.css";

function median(samples: number[]) {
  return samples.sort((a, b) => a - b)[Math.floor(samples.length / 2)].toFixed(3);
}

// Preserve the old centered flex line boxes even when a word is wider than
// the button. The placeholder must clip without becoming a scroll container.
function checkPlaceholderLayout(button: HTMLButtonElement) {
  const range = document.createRange();
  range.selectNodeContents(button);
  const lines = () => Array.from(range.getClientRects(), r => [r.x, r.y, r.width, r.height]).flat();
  const current = lines();
  button.style.overflow = "hidden";
  const reference = lines();
  button.style.removeProperty("overflow");
  if (!current.length || current.length !== reference.length || current.some((n, i) => n !== reference[i])) {
    throw Error(`Placeholder wrapping or alignment changed: ${current} / ${reference}`);
  }
  button.scrollTop = button.scrollLeft = 16;
  if (button.scrollTop || button.scrollLeft || getComputedStyle(button).overflow !== "clip") {
    throw Error("Plain placeholder created an inner scroll container");
  }
}

// Compare the resolved border, not CSS syntax. The left pixel is the original
// translucent ink over the node background, the right is the new border alone.
function checkBorder(button: HTMLButtonElement, ink: string) {
  const style = getComputedStyle(button);
  const ctx = document.createElement("canvas").getContext("2d")!;
  ctx.fillStyle = style.backgroundColor;
  ctx.fillRect(0, 0, 1, 1);
  ctx.fillStyle = ink;
  ctx.fillRect(0, 0, 1, 1);
  ctx.fillStyle = style.borderTopColor;
  ctx.fillRect(1, 0, 1, 1);
  const pixels = ctx.getImageData(0, 0, 2, 1).data;
  if (pixels[7] !== 255 || pixels.slice(0, 3).some((channel, i) => Math.abs(channel - pixels[i + 4]) > 1) ||
      style.borderTopLeftRadius !== "8px" || style.borderTopWidth !== "1px") {
    throw Error(`Unexpected rounded border ${button.dataset.nodeId}: ${ink} / ${style.borderTopColor} (${pixels})`);
  }
}

async function run() {
  setLanguage("en");
  const { scene, ids } = canvasGrid();
  const host = document.getElementById("root")!;
  host.style.cssText = "position:relative;width:800px;height:520px;overflow:hidden;--loom-theme-accent:#0cf;--loom-theme-secondary:#06b6d4";
  const root = createRoot(host);
  const view = (scale: number) => {
    const layout = viewportLayout(scene, { scale, offsetX: -2400, offsetY: -1600 });
    const x = 2400 * scale - 400, y = 1600 * scale - 260;
    return { layout, x, y };
  };
  const fit = view(.1375), zoom = view(1), panned = { ...zoom, x: zoom.x + 480 };
  let highlighted = new Set<string>();
  let selected = "";
  let clicks = 0;
  const select = (id: string) => { selected = id; clicks++; };
  const commit = ({ layout, x, y }: typeof fit, snapshot = scene, selection: string | null = null,
    onSelect = select, interactive = true) => {
    flushSync(() => root.render(
      <div className="otter-canvas-scene" style={{ transform: `translate(${-x}px, ${-y}px)` }}>
        <OtterCanvasNodeLayer snapshot={snapshot} layout={layout} large={true} clip={null}
          surfaceWidth={800} surfaceHeight={520} selectedNodeId={selection} highlighted={highlighted}
          baseUrl="/first" hasNodes={interactive} onSelect={onSelect} />
      </div>,
    ));
  };
  const render = (frame: typeof fit, snapshot = scene, selection: string | null = null) => {
    const start = performance.now();
    commit(frame, snapshot, selection);
    const { layout } = frame;
    const rect = host.firstElementChild!.firstElementChild!.lastElementChild!.getBoundingClientRect();
    const elapsed = performance.now() - start;
    if (Math.abs(rect.width - Math.max(24, 80 * layout.scale)) > .1) throw Error(`Wrong width ${rect.width}`);
    return elapsed;
  };
  const mounts: number[] = [], commits: number[] = [], layouts: number[] = [];
  for (let i = 0; i < 19; i++) {
    flushSync(() => root.render(null));
    const start = performance.now();
    commit(fit);
    const committed = performance.now();
    const rect = host.firstElementChild!.firstElementChild!.lastElementChild!.getBoundingClientRect();
    const end = performance.now();
    if (rect.width !== 24 || rect.height !== 24) throw Error("Initial button lost its minimum hit area");
    if (i >= 4) {
      commits.push(committed - start);
      layouts.push(end - committed);
      mounts.push(end - start);
    }
  }
  const elements = () => host.querySelectorAll(".otter-canvas-node-layer *").length;
  const full = elements();
  const buttons = host.querySelectorAll<HTMLButtonElement>(".otter-canvas-node");
  const first = buttons[0], center = buttons[528];
  const compact = (button: HTMLButtonElement) => getComputedStyle(button).contentVisibility === "hidden";
  const compactEnabled = matchMedia("(forced-colors: none)").matches;
  const centerBox = center.getBoundingClientRect();
  if (compact(center) !== compactEnabled || (compactEnabled && getComputedStyle(center).backgroundSize !== "8px 2px") ||
      center.title !== uiTextFor("en", "otter.node.previewUnavailable") ||
      document.elementFromPoint(centerBox.left + 8, centerBox.top + 8) !== center) {
    throw Error("Compact placeholder lost its marker, tooltip or hit target");
  }
  center.focus({ preventScroll: true });
  if (document.activeElement !== center || compact(center) || center.textContent !== center.title) {
    throw Error("Compact button did not reveal the localized text on focus");
  }
  first.focus({ preventScroll: true });
  const edits = new MutationObserver(() => {});
  edits.observe(first.parentElement!, { subtree: true, attributes: true, childList: true });
  render(view(.25));
  if (compact(center) !== compactEnabled) throw Error("Compact mode ended too early");
  render(view(.251));
  if (compact(center) || getComputedStyle(center).backgroundImage !== "none" ||
      edits.takeRecords().some(change => change.target !== first.parentElement || change.type !== "attributes")) {
    throw Error("Zoom rewrote individual buttons or kept their compact markers");
  }
  edits.disconnect();
  checkPlaceholderLayout(center);
  render(zoom);
  checkPlaceholderLayout(center);
  render(fit);
  const override = document.createElement("style");
  document.head.appendChild(override);
  // Isolate the border cost at fit. Detail and pan still compare eager text layout.
  // Disable interpolation in both lanes so no sample mixes shadow sizes.
  const stable = ".otter-canvas-node { transition: none !important; }";
  async function measure(a: typeof fit, b: typeof fit) {
    const reference: number[] = [], current: number[] = [], oldFrames: number[] = [], frames: number[] = [];
    const baseline = a === fit ? "border-color: color-mix(in srgb, var(--loom-theme-secondary) 68%, transparent)" :
      "content-visibility: visible";
    for (const force of [true, false, false, true]) {
      override.textContent = stable + (force ? `.otter-canvas-node--plain { ${baseline} !important; }` : "");
      await new Promise(requestAnimationFrame);
      for (let i = 0; i < 12; i++) {
        const start = performance.now();
        const elapsed = render(i % 2 ? a : b);
        await new Promise(requestAnimationFrame);
        if (i < 3) continue;
        (force ? reference : current).push(elapsed);
        (force ? oldFrames : frames).push(performance.now() - start);
      }
    }
    override.textContent = stable;
    return [reference, current, oldFrames, frames].map(median).join(" ");
  }
  const overview = await measure(fit, view(.16));
  const detail = await measure(zoom, view(1.15));
  const cropped = elements();
  const pan = await measure(zoom, panned);
  if (full !== ids.length || cropped !== ids.length) {
    throw Error(`Plain nodes should only need their button: ${full} / ${cropped}`);
  }
  if (buttons.length !== ids.length || document.activeElement !== first ||
      [...buttons].some((button, i) => !button.isConnected || button.disabled || button.tabIndex !== 0 ||
        button.getAttribute("aria-label") !== ids[i] || button.getAttribute("aria-pressed") !== "false")) {
    throw Error("Viewport changes replaced a button or broke keyboard navigation");
  }
  center.click();
  if (selected !== ids[528] || center.textContent !== uiTextFor("en", "otter.node.previewUnavailable")) {
    throw Error("Missing node action or placeholder");
  }
  render({ ...zoom, x: 4400, y: 2900 });
  await new Promise(requestAnimationFrame);
  await new Promise(requestAnimationFrame);
  const last = buttons[buttons.length - 1];
  const rect = last.getBoundingClientRect();
  if (document.elementFromPoint(rect.left + 10, rect.top + 10) !== last || document.activeElement !== first ||
      !last.checkVisibility({ contentVisibilityAuto: true }) || last.textContent !== center.textContent) {
    throw Error("A distant button did not become visible and interactive on pan, or focus moved");
  }
  // An unselected metadata-only refresh should compare IDs once, not read
  // them again to construct and reconcile a fresh set of keyed elements.
  let keyReads = 0;
  const countedClone = (changed = -1) => {
    const next = structuredClone(scene);
    next.nodes.forEach((node, i) => {
      if (i === changed) return;
      Object.defineProperty(node, "id", { get() { keyReads++; return ids[i]; } });
    });
    keyReads = 0;
    return next;
  };
  const cloned = countedClone();
  cloned.nodes[0].workflowNodeId = "updated";
  commit(fit, cloned);
  if (keyReads > ids.length) throw Error(`Metadata refresh read ${keyReads} button keys`);
  const renamed = countedClone(ids.length - 1);
  renamed.nodes[ids.length - 1].label = "Last button";
  commit(fit, renamed);
  if (keyReads > ids.length - 1 || last.getAttribute("aria-label") !== "Last button") {
    throw Error(`Sparse refresh revisited unchanged buttons or lost the label (${keyReads} key reads)`);
  }
  // Batch commits to resolve sub-millisecond changes without timing cloning.
  const metadata: number[] = [], relabel: number[] = [];
  for (const changeLabel of [false, true, true, false]) {
    const snapshots = Array.from({ length: 10 }, (_, i) => {
      const next = structuredClone(scene);
      const tail = next.nodes[next.nodes.length - 1];
      tail.workflowNodeId = `step-${i}`;
      if (changeLabel && !(i % 2)) tail.label = "Renamed";
      return next;
    });
    for (let block = 0; block < 12; block++) {
      const start = performance.now();
      for (const snapshot of snapshots) commit(fit, snapshot);
      if (block >= 2) (changeLabel ? relabel : metadata).push((performance.now() - start) / snapshots.length);
      if (!last.isConnected || last.getAttribute("aria-label") !== ids[ids.length - 1] || document.activeElement !== first) {
        throw Error("Snapshot refresh lost focus or left the last button stale");
      }
    }
  }
  // Shift the rest of the list without removing the focused first node or border fixtures.
  const shifted = structuredClone(scene);
  shifted.nodes.splice(10, 1);
  const shifts: number[] = [];
  for (let i = 0; i < 42; i++) {
    const start = performance.now();
    commit(fit, i % 2 ? scene : shifted);
    if (i >= 6) shifts.push(performance.now() - start);
    if (first.parentElement!.children[i % 2 ? 528 : 527] !== center || document.activeElement !== first ||
        first.parentElement!.lastElementChild !== last) throw Error("Insertion or removal replaced a surviving button");
  }
  const failed = structuredClone(scene);
  failed.nodes[1].kind = "screenshot";
  failed.nodes[2].kind = "unknown";
  failed.nodes[528].status = "error";
  failed.nodes[528].errorMessage = "failure detail";
  failed.nodes[4].width = 240;
  failed.nodes[5].height = 240;
  highlighted.add(ids[0]);
  render(fit, failed, ids[0]);
  if ([center, buttons[4], buttons[5]].some(button => compact(button) || button.title) ||
      compact(buttons[3]) !== compactEnabled) throw Error("Large or failed nodes used the compact placeholder");
  checkBorder(first, "rgba(6,182,212,.68)");
  checkBorder(center, "rgba(255,107,107,.9)");
  checkBorder(buttons[1], "rgba(247,248,239,.22)");
  if (getComputedStyle(buttons[2]).borderTopStyle !== "dashed") throw Error("Unknown node lost its dashed border");
  host.style.setProperty("--loom-theme-secondary", "#a060ff");
  checkBorder(buttons[3], "rgba(160,96,255,.68)");
  const shadows = () => [first, center, buttons[1]].map(button => getComputedStyle(button).boxShadow);
  const [selection, error, idle] = shadows();
  render(zoom, failed, ids[0]);
  const detailShadows = shadows();
  if (selection === "none" || error === "none" || selection === error || selection !== detailShadows[0] ||
      error !== detailShadows[1] || !idle.includes("0px 1px 2px") || !detailShadows[2].includes("0px 2px 8px")) {
    throw Error(`Unexpected selection, error or idle shadows: ${selection}, ${error}, ${idle} / ${detailShadows}`);
  }
  render(view(.4), failed, ids[0]);
  if (shadows()[2] !== detailShadows[2]) throw Error("Sparse zoom retained the overview shadow");
  override.remove();
  const shadowTransitions = () => host.getAnimations({ subtree: true }).filter(animation =>
    animation instanceof CSSTransition && animation.transitionProperty === "box-shadow").length;
  render(fit, failed, ids[0]);
  const entering = shadowTransitions();
  await new Promise(requestAnimationFrame);
  render(zoom, failed, ids[0]);
  const leaving = shadowTransitions();
  if (entering || leaving) throw Error(`Zoom started ${entering} / ${leaving} shadow transitions`);
  highlighted = new Set(ids);
  render(fit, failed, ids[0]);
  const bulk = shadows();
  if (bulk[1] !== error || !bulk[0].includes("0px 0px 0px 3px") || !bulk[0].includes("0px 1px 2px") || shadowTransitions()) {
    throw Error(`Unexpected bulk highlight or error shadow: ${bulk}`);
  }
  render(zoom, failed, ids[0]);
  if (shadows()[0] !== selection || shadowTransitions()) throw Error("Detail failed to restore the selection shadow immediately");
  render({ ...zoom, layout: viewportLayout(failed, { scale: 1, offsetX: -2400, offsetY: -1600 }) }, failed);
  flushSync(() => setLanguage("zh-Hans"));
  if (!center.textContent?.includes(uiTextFor("zh-Hans", "otter.node.executionFailed")) ||
      !center.textContent.includes("failure detail") || !center.classList.contains("otter-canvas-node--status-error")) {
    throw Error("Execution error lost detail or did not follow the language switch");
  }
  render(fit);
  if (first.textContent !== uiTextFor("zh-Hans", "otter.node.previewUnavailable") || center.textContent !== first.textContent ||
      center.title !== center.textContent || compact(center) !== compactEnabled) {
    throw Error("Restored placeholders retained the old error or language");
  }
  checkPlaceholderLayout(first);
  render(view(.32));
  checkPlaceholderLayout(center);
  render(fit);
  // Isolate selection commits from style/layout and the SVG overlay.
  let checks = 0;
  class Row extends Set<string> {
    has(id: string) { checks++; return super.has(id); }
  }
  const rows = [new Row(ids.slice(512, 544)), new Row(ids.slice(544, 576))];
  const switches: number[] = [];
  let peak = 0;
  for (let i = 0; i < 40; i++) {
    highlighted = rows[i % 2];
    checks = 0;
    const start = performance.now();
    commit(fit, scene, ids[i % 2 ? 560 : 528]);
    if (i >= 8) {
      switches.push(performance.now() - start);
      peak = Math.max(peak, checks);
    }
    if (center.getAttribute("aria-pressed") !== String(i % 2 === 0) ||
        buttons[560].getAttribute("aria-pressed") !== String(i % 2 === 1)) throw Error("Row switch lost selection");
  }
  if (peak > 64) throw Error(`Switching two 32-node rows took ${peak} membership checks`);
  checks = 0;
  const refreshed = structuredClone(scene);
  refreshed.nodes[560].status = "error";
  commit(fit, refreshed, ids[560]);
  if (checks || buttons[560].getAttribute("aria-pressed") !== "true" || !buttons[560].classList.contains("otter-canvas-node--status-error")) {
    throw Error("Status refresh rescanned or lost the highlighted row");
  }
  const reordered = structuredClone(scene);
  [reordered.nodes[560], reordered.nodes[700]] = [reordered.nodes[700], reordered.nodes[560]];
  reordered.nodes[700].status = "error";
  commit(fit, reordered, ids[560]);
  if (first.parentElement!.children[700] !== buttons[560] || buttons[560].getAttribute("aria-pressed") !== "true" ||
      !buttons[560].classList.contains("otter-canvas-node--status-error")) throw Error("Reorder lost the selected button");
  const before = clicks;
  buttons[560].querySelector<HTMLElement>(".otter-canvas-node__placeholder-title")!.click();
  if (clicks !== before + 1 || selected !== ids[560]) throw Error("Nested click did not select its reordered button exactly once");
  edits.observe(first.parentElement!, { subtree: true, attributes: true, childList: true });
  highlighted = new Set([...ids.slice(545, 576), ids[700], "absent"]);
  commit(fit, reordered, ids[560]);
  const delta = edits.takeRecords();
  edits.disconnect();
  if (delta.length !== 2 || delta.some(change => change.attributeName !== "aria-pressed")) {
    throw Error(`Overlapping selection rewrote ${delta.length} DOM entries instead of two pressed states`);
  }
  if (buttons[544].getAttribute("aria-pressed") !== "false" || buttons[700].getAttribute("aria-pressed") !== "true" ||
      document.activeElement !== first) throw Error("Overlapping selection used stale positions or moved focus");
  const removed = structuredClone(reordered);
  removed.nodes.splice(700, 1);
  commit(fit, removed, ids[700]);
  if (buttons[560].isConnected) throw Error("Removed node stayed connected");
  commit(fit, reordered, ids[700]);
  const restored = first.parentElement!.children[700];
  if (restored.getAttribute("aria-pressed") !== "true") throw Error("New button did not inherit the active selection");
  commit(fit, reordered, null);
  if ([...first.parentElement!.children].some(button => button.getAttribute("aria-pressed") !== "false")) {
    throw Error("Selection did not clear");
  }
  const firstSelections: number[] = [];
  highlighted = rows[0];
  for (let i = 0; i < 9; i++) {
    flushSync(() => root.render(null));
    render(fit);
    checks = 0;
    const start = performance.now();
    commit(fit, scene, ids[528]);
    firstSelections.push(performance.now() - start);
    if (checks > 32 || host.querySelectorAll('[aria-pressed="true"]').length !== 32) throw Error("Incorrect initial selection");
  }
  // Updating only the world origin must reposition existing buttons. The
  // unscaled fallback still uses the supplied projected layout directly.
  const moved = { ...scene, bounds: { ...scene.bounds, x: scene.bounds.x - 120, y: scene.bounds.y + 160 } };
  const mounted = host.querySelector<HTMLButtonElement>(".otter-canvas-node")!;
  let action = "";
  const alternate = (id: string) => { action = id; };
  commit(fit, scene, null, alternate);
  mounted.click();
  if (action !== ids[0]) throw Error("Reused a stale selection callback");
  commit(fit, scene, null, alternate, false);
  if (!mounted.disabled) throw Error("Cached button stayed interactive");
  commit(fit, { ...scene, bounds: { ...scene.bounds, x: NaN } });
  if (mounted.disabled || parseFloat(mounted.style.left) !== -50) throw Error("Invalid origin broke button refresh");
  const position = () => [parseFloat(mounted.style.left), parseFloat(mounted.style.top)];
  commit(fit, moved);
  const [x, y] = position();
  if (!mounted.isConnected || x !== 2.5 || y !== -5) throw Error(`Wrong world offset ${x}/${y}`);
  const tiny = view(.01);
  commit(tiny, moved);
  if (!mounted.isConnected || position().some(value => value !== 0)) throw Error("Applied world offset to projected layout");
  const unusual = structuredClone(scene);
  let metadataReads = 0;
  for (const node of unusual.nodes) {
    Object.defineProperty(node, "resultCandidates", { enumerable: true, get() { metadataReads++; return null; } });
  }
  Object.assign(unusual.nodes[0], { x: NaN, y: Infinity, width: -4, height: 0 });
  commit(fit, unusual);
  if (metadataReads) throw Error(`Button layout copied unrelated workflow data ${metadataReads} times`);
  if (position().some(value => value !== 50) || Math.abs(parseFloat(mounted.style.width) - 100 / 4800) > .0001 ||
      Math.abs(parseFloat(mounted.style.height) - 100 / 3200) > .0001) throw Error("World geometry lost its finite fallback");
  root.unmount();
  return `PASS ${full} ${cropped} ${median(mounts)} ${overview} ${detail} ${pan} ${peak} ${median(switches)} ${median(firstSelections)} ${median(commits)} ${median(layouts)} ${median(metadata)} ${median(relabel)} ${median(shifts)}`;
}

void run().then(finish, error => finish(String(error)));
function finish(body: string) { void fetch("/result", { method: "POST", body }); }
