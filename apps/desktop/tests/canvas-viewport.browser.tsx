// npm run test:account-browser -- canvas-viewport. Overview and detail frame timings
// include the next frame. Only correctness and structural costs gate.
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { OtterCanvasThumbnail } from "../src/components/otter/OtterCanvasThumbnail";
import { MinimapGraph } from "../src/components/otter/OtterCanvasMinimapGraph";
import { setLanguage } from "../src/i18n/index";
import { ioSnapshot } from "../src/services/otterCanvas.test-fixtures";
import { canvasGrid } from "./canvas-grid";
import { checkCanvasWires } from "./canvas-wire-checks";
import { checkPortBatches } from "./canvas-port-checks";
import { checkPortGlows, checkSelectionPaint } from "./canvas-glow-checks";
import "@neuro/ui/styles.css";
import "../src/styles/foundation.css";
import "../src/styles/otter-canvas-controls.css";
import "../src/styles/otter-canvas-surface.css";

const network = window.fetch.bind(window);
window.fetch = async (input) => {
  if (String(input).endsWith("/workflows")) return Response.json({ workflows: [] });
  if (String(input).endsWith("/sources")) return Response.json({ devices: [], desktops: [] });
  throw Error(`Unexpected request: ${input}`);
};

function percentile(values: number[], fraction: number) {
  return values.sort((a, b) => a - b)[Math.floor(values.length * fraction)].toFixed(3);
}

// Count actual projection calls, independent of clock noise. A changed map
// origin must still repaint every batch even if the snapshot didn't change.
function checkProjection(scene: ReturnType<typeof ioSnapshot>) {
  const root = createRoot(document.getElementById("root")!);
  let calls = 0;
  const project = (x: number, y: number) => { calls++; return { x, y }; };
  const render = (snapshot: typeof scene, toMap = project, mapScale = 1) => {
    calls = 0;
    flushSync(() => root.render(<svg><MinimapGraph snapshot={snapshot} selectedNodeId={null}
      highlighted={new Set()} toMap={toMap} mapScale={mapScale} /></svg>));
    return calls;
  };
  const full = render(scene);
  const moved = structuredClone(scene);
  moved.nodes[512].x += 32;
  const partial = render(moved);
  if (full !== scene.nodes.length + 2 * scene.edges.length || partial <= 0 || partial > full / 10 ||
      render(structuredClone(moved)) !== 0) throw Error(`Unexpected projection count: ${full} / ${partial}`);
  const translated = (x: number, y: number) => project(x + 25, y + 30);
  if (render(moved, translated) !== full || render(moved, translated, 0.5) !== scene.nodes.length ||
      document.querySelector(".otter-canvas-minimap__node")?.getAttribute("width") !== "40") {
    throw Error("A new projection or map scale did not invalidate the right batches");
  }
  // In the same browser, force all batches to project by supplying an equivalent
  // new transform. Both lanes use the same geometry cache; this is not an old build.
  const redraw: number[] = [], incremental: number[] = [];
  for (const force of [true, false, false, true]) {
    for (let i = 0; i < 32; i++) {
      const next = structuredClone(i % 2 === 0 ? moved : scene);
      const toMap = force ? (x: number, y: number) => project(x, y) : project;
      const start = performance.now();
      const count = render(next, toMap);
      const elapsed = performance.now() - start;
      if (i < 4) continue;
      if (count !== (force ? full : partial)) throw Error(`Unexpected projection count during refresh: ${count}`);
      (force ? redraw : incremental).push(elapsed);
    }
  }
  root.unmount();
  return `${full} ${partial} ${percentile(redraw, .5)} ${percentile(incremental, .5)}`;
}

// Alternate on/off blocks so warm-up and GC don't consistently favor one mode.
function measureMinimap(
  scene: ReturnType<typeof ioSnapshot>, render: (snapshot: typeof scene) => void,
  surface: HTMLElement, toggle: HTMLButtonElement,
) {
  const off: number[] = [], on: number[] = [];
  let shown = false;
  for (const enabled of [false, true, true, false]) {
    if (shown !== enabled) flushSync(() => toggle.click());
    shown = enabled;
    const lines = surface.querySelectorAll(".otter-canvas-minimap line");
    const rects = surface.querySelectorAll(".otter-canvas-minimap__node");
    if (lines.length !== (enabled ? scene.edges.length : 0)) throw Error("Wrong minimap visibility");
    const rect = rects[512], outgoing = lines[496], crossing = lines[lines.length - 1];
    const original = [rect?.getAttribute("x"), outgoing?.getAttribute("x1"), crossing?.getAttribute("x1")];
    const untouched = lines[0]?.getAttribute("x1");
    for (let i = 0; i < 24; i++) {
      const next = structuredClone(scene);
      if (i % 2 === 0) next.nodes[512].x += 32;
      const start = performance.now();
      render(next);
      if (i >= 4) (enabled ? on : off).push(performance.now() - start);
      if (!enabled) continue;
      const values = [rect.getAttribute("x"), outgoing.getAttribute("x1"), crossing.getAttribute("x1")];
      if (values.some((value, j) => (value !== original[j]) !== (i % 2 === 0)) ||
          !lines[0].isConnected || lines[0].getAttribute("x1") !== untouched) {
        throw Error("Offscreen move lost a minimap dependency");
      }
    }
  }
  return `${percentile(off, .5)} ${percentile(on, .5)}`;
}

async function checkPreviews(
  graph: ReturnType<typeof ioSnapshot>, render: (snapshot: typeof graph) => void,
  node: (i: number) => HTMLButtonElement,
) {
  const reads: string[] = [];
  const bytes = Uint8Array.from(atob("R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw=="), c => c.charCodeAt(0));
  Reflect.set(window, "isTauri", true);
  Reflect.set(window, "__TAURI_INTERNALS__", {
    invoke: async (command: string, { path }: { path: string }) => {
      if (command !== "read_otter_canvas_preview") throw Error(`Unexpected command: ${command}`);
      reads.push(path);
      return bytes.buffer;
    },
  });
  const loaded = async (i: number) => {
    const end = performance.now() + 3000;
    while (performance.now() < end) {
      const image = node(i).querySelector("img");
      if (image?.naturalWidth === 1) return image.src;
      await new Promise(requestAnimationFrame);
    }
    throw Error(`Missing visible preview: ${i}, reads: ${reads.length}`);
  };
  try {
    const next = structuredClone(graph);
    for (const i of [528, 538]) {
      next.nodes[i].previewAvailable = true;
      next.nodes[i].previewUrl = `/v1/hook-bridge/canvas/nodes/pin-${i}/preview?v=one`;
    }
    render(next);
    const first = await loaded(528);
    if (reads.join() !== next.nodes[528].previewUrl) throw Error("Read a distant preview");
    // Move just beyond the tight SVG window, but inside the preview prefetch band.
    const near = structuredClone(next);
    const scale = node(528).getBoundingClientRect().width / next.nodes[528].width;
    near.nodes[528].x += (400 + 160) / scale;
    render(near);
    if (node(528).querySelector("img")?.src !== first || reads.join() !== next.nodes[528].previewUrl) {
      throw Error("SVG culling evicted a prefetched preview");
    }
    const shifted = structuredClone(next);
    shifted.nodes[528].x = next.nodes[538].x;
    shifted.nodes[538].x = next.nodes[528].x;
    shifted.nodes[538].previewUrl = "/v1/hook-bridge/canvas/nodes/pin-538/preview?v=two";
    render(shifted);
    await loaded(538);
    if (node(528).querySelector("img") || reads.length !== 2 || reads[1] !== shifted.nodes[538].previewUrl ||
        await network(first).then(() => true, () => false)) throw Error("Stale preview or leaked object URL");
    render(graph);
  } finally {
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
    Reflect.deleteProperty(window, "isTauri");
  }
}

// Exercise the actual keyboard zoom, including nodes and SVG, not just the
// synchronous React commit. Alternate blocks so warmup doesn't favor one lane.
async function measureOverview(surface: HTMLElement, press: (key: string) => number) {
  if (!getComputedStyle(surface).getPropertyValue("--loom-theme-secondary").trim() ||
      !surface.querySelector(".otter-canvas-node-layer[data-overview][data-compact]")) throw Error("Missing themed overview");
  const override = document.createElement("style");
  document.head.appendChild(override);
  const reference: number[] = [], normal: number[] = [];
  try {
    for (const force of [true, false, false, true]) {
      override.textContent = force ? `.otter-canvas-node--small-placeholder {
        content-visibility: auto !important; background-image: none !important; }` : "";
      await new Promise(requestAnimationFrame);
      const sample = surface.querySelector(".otter-canvas-node--plain:not(:hover, :focus)")!;
      if ((getComputedStyle(sample).contentVisibility === "hidden") !== (!force && matchMedia("(forced-colors: none)").matches)) {
        throw Error("Unexpected placeholder benchmark mode");
      }
      for (let i = 0; i < 24; i++) {
        const start = performance.now();
        press(i % 2 ? "Home" : "+");
        await new Promise(requestAnimationFrame);
        if (i >= 4) (force ? reference : normal).push(performance.now() - start);
      }
    }
  } finally {
    override.remove();
  }
  return `${percentile(reference, .5)} ${percentile(normal, .5)}`;
}

// Keep the synchronous zoom benchmark separate. This one also flushes layout
// and waits for the next frame on the themed graph with wires and labels.
async function measureDetail(center: HTMLButtonElement, press: (key: string) => number) {
  const layouts: number[] = [], frames: number[] = [], commits: number[] = [];
  await new Promise(requestAnimationFrame);
  const width = center.getBoundingClientRect().width;
  for (let i = 0; i < 44; i++) {
    const start = performance.now();
    const commit = press(i % 2 ? "-" : "+");
    const next = center.getBoundingClientRect().width;
    const layout = performance.now() - start;
    if (i % 2 ? Math.abs(width - next) > .1 : next <= width) throw Error("Detail zoom changed its camera range");
    await new Promise(requestAnimationFrame);
    if (i >= 4) {
      layouts.push(layout);
      commits.push(commit);
      frames.push(performance.now() - start);
    }
  }
  return `${percentile(commits, .5)} ${percentile(layouts, .5)} ${percentile(frames, .5)} ${percentile(frames, .95)}`;
}

// On this grid the eighth step is dense, but the ninth is already sparse
// enough for individual filters. Only the tenth step is above 50% zoom.
async function measureMidZoom(surface: HTMLElement, center: HTMLButtonElement, press: (key: string) => number) {
  const svg = surface.querySelector(".otter-canvas-edges")!;
  const dense = () => {
    if (!svg.hasAttribute("data-overview") || !svg.querySelector("[data-batches]")) {
      throw Error("Detail culling changed the dense overview budget");
    }
  };
  dense();
  press("+");
  const timing = await measureDetail(center, press);
  await checkPortGlows(svg);
  press("+");
  await checkPortGlows(svg);
  press("-");
  const detail = () => {
    const wires = svg.querySelectorAll(".otter-canvas-wire-group");
    if (svg.hasAttribute("data-overview") || wires.length !== 241 ||
        svg.querySelectorAll(".otter-canvas-port__badge[marker-start]").length !== 464 ||
        svg.querySelectorAll(".otter-canvas-port__socket").length !== 464 ||
        svg.querySelectorAll(".otter-canvas-edge-flow").length !== wires.length) {
      throw Error("Mid zoom lost detail or retained distant geometry");
    }
    const line = wires[wires.length - 1].getBoundingClientRect();
    const view = surface.getBoundingClientRect(), node = center.getBoundingClientRect();
    if (line.left >= view.left || line.right <= view.right || Math.abs(line.top - node.top - node.height / 2) > .1) {
      throw Error("Mid zoom lost or misplaced the through-wire");
    }
    return node.width;
  };
  const low = detail();
  const observer = new MutationObserver(() => {});
  observer.observe(svg, { childList: true, subtree: true });
  press("+");
  const high = detail();
  press("-");
  const changes = observer.takeRecords();
  observer.disconnect();
  if (low >= 40 || high <= 40 || detail() !== low || changes.length || !svg.isConnected) {
    throw Error(`Zoom across 50% remounted SVG children or changed range: ${changes.length}`);
  }
  flushSync(() => center.click());
  const active = svg.querySelector(".otter-canvas-port--active .otter-canvas-port__badge");
  if (!active || active.hasAttribute("marker-start") || getComputedStyle(active).filter === "none" ||
      !svg.querySelector(".otter-canvas-port--connected .otter-canvas-port__badge[marker-start]")) {
    throw Error("Selection lost its themed glow or changed unrelated ports");
  }
  checkSelectionPaint(svg, active, () => flushSync(() => center.click()));
  detail();
  // A blocked image must restore the native shadow, not leave dangling references.
  flushSync(() => svg.querySelector("marker image")!.dispatchEvent(new Event("error")));
  if (svg.querySelector("marker image, [marker-start]") ||
      getComputedStyle(svg.querySelector(".otter-canvas-port__badge")!).filter === "none") {
    throw Error("Failed glow did not restore the CSS filter");
  }
  press("-");
  dense();
  press("+");
  return timing;
}

// Switch between adjacent components through the actual node buttons. Only the
// middle row has a through-wire, so stale highlights cannot pass on counts alone.
async function measureSelection(surface: HTMLElement, center: HTMLButtonElement, neighbor: HTMLButtonElement) {
  const samples: number[] = [];
  for (let i = 0; i < 40; i++) {
    const current = i % 2 ? neighbor : center, other = i % 2 ? center : neighbor;
    const start = performance.now();
    flushSync(() => current.click());
    if (i >= 8) samples.push(performance.now() - start);
    if (current.getAttribute("aria-pressed") !== "true" || other.getAttribute("aria-pressed") !== "false" ||
        surface.querySelectorAll('.otter-canvas-node[aria-pressed="true"]').length !== 32 ||
        surface.querySelectorAll(".otter-canvas-edge--active").length !== (i % 2 ? 31 : 32)) {
      throw Error(`Selection did not follow the clicked component at step ${i}`);
    }
    if (i % 8 === 7) await new Promise(requestAnimationFrame);
  }
  if (checkPortBatches(surface).active !== 62) throw Error("Component change lost active ports");
  flushSync(() => neighbor.click());
  if (checkPortBatches(surface).active || checkCanvasWires(surface).active) throw Error("Selection was not cleared");
  return percentile(samples, .5);
}

async function checkLargeSelection(surface: HTMLElement, center: HTMLButtonElement, press: (key: string) => number,
  scene: ReturnType<typeof ioSnapshot>, render: (snapshot: typeof scene) => void) {
  const connected = structuredClone(scene);
  for (const node of connected.nodes) node.componentId = "all";
  render(connected);
  const layer = surface.querySelector(".otter-canvas-scene")!;
  const count = (selector: string) => layer.querySelectorAll(selector).length;
  const animations = () => layer.getAnimations({ subtree: true }).length;
  await new Promise(requestAnimationFrame);
  flushSync(() => center.click());
  const entering = animations();
  const extra = count(".otter-canvas-edge-flow, .otter-canvas-edge-halo");
  if (count('.otter-canvas-node[aria-pressed="true"]') !== scene.nodes.length ||
      checkCanvasWires(layer).active !== scene.edges.length ||
      checkPortBatches(layer).active !== 1984 || getComputedStyle(center).boxShadow === "none") {
    throw Error("Large selection lost its pressed buttons, ports or directional markers");
  }
  const samples: number[] = [];
  const commits: number[] = [];
  for (let i = 0; i < 54; i++) {
    const start = performance.now();
    const cost = press(i % 2 ? "Home" : "+");
    await new Promise(requestAnimationFrame);
    if (i >= 6) {
      samples.push(performance.now() - start);
      commits.push(cost);
    }
  }
  flushSync(() => center.click());
  const leaving = animations();
  if (entering || leaving || extra || count('.otter-canvas-node[aria-pressed="true"], .otter-canvas-edge--active, .otter-canvas-port--active')) {
    throw Error(`Large selection: animations ${entering}/${leaving}, decorations ${extra}, zoom ${percentile(samples, .5)} ms`);
  }
  return `${percentile(samples, .5)} ${percentile(commits, .5)} ${percentile(samples, .95)}`;
}

async function run() {
  setLanguage("en");
  const { scene, ids, links } = canvasGrid();
  const root = createRoot(document.getElementById("root")!);
  const render = (snapshot: typeof scene) => flushSync(() => root.render(
    <LoomUiProvider><div style={{ width: 800, height: 600 }}>
      <OtterCanvasThumbnail snapshot={snapshot} baseUrl="/first" error={null} />
    </div></LoomUiProvider>,
  ));
  render(scene);
  const surface = document.querySelector<HTMLElement>(".otter-canvas-surface")!;
  surface.style.width = "800px";
  surface.style.height = "520px";
  await new Promise(requestAnimationFrame);
  await new Promise(requestAnimationFrame);
  const press = (key: string) => {
    const start = performance.now();
    flushSync(() => surface.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true })));
    return performance.now() - start;
  };
  const node = (i: number) => surface.querySelector<HTMLButtonElement>(`[data-node-id="${ids[i]}"]`)!;
  const wires = () => surface.querySelectorAll(".otter-canvas-wire-group");
  press("Home");
  if (checkCanvasWires(surface).total !== links.length) throw Error("Missing wires at fit zoom");
  const overview = await measureOverview(surface, press);
  const first = node(0);
  const center = node(528);
  first.focus({ preventScroll: true });
  for (let i = 0; i < 8; i++) press("+");
  const mid = await measureMidZoom(surface, center, press);
  for (let i = 9; i < 15; i++) press("+");
  const detail = await measureDetail(center, press);
  const zoom = [];
  for (let i = 0; i < 26; i++) {
    const elapsed = press(i % 2 ? "-" : "+");
    if (i >= 4) zoom.push(elapsed);
  }
  const elements = surface.querySelectorAll(".otter-canvas-scene *").length;
  if (elements > 1900 || wires().length > 48 || surface.querySelectorAll(".otter-canvas-port").length > 180) {
    throw Error(`Distant overlays were not trimmed: ${elements} elements`);
  }
  if (document.activeElement !== first || node(528) !== center || surface.querySelectorAll(".otter-canvas-node").length !== ids.length) {
    throw Error("Zoom replaced keyboard targets");
  }
  const bounds = surface.getBoundingClientRect();
  const box = center.getBoundingClientRect();
  const crossing = wires()[wires().length - 1].getBoundingClientRect();
  if (crossing.left >= bounds.left || crossing.right <= bounds.right ||
      Math.abs(box.left - bounds.left - bounds.width / 2) > 0.1 ||
      Math.abs(crossing.top - box.top - box.height / 2) > 0.1 || !center.firstChild) {
    throw Error("Center node or through-wire missing");
  }
  const beforePan = new Set(wires());
  const distant = node(538);
  const skipped = (button: Element) => getComputedStyle(button).contentVisibility === "hidden";
  if (!skipped(distant) || skipped(center) || skipped(first) || distant.tabIndex !== 0 ||
      distant.getAttribute("aria-label") !== ids[538] || distant.textContent !== center.textContent) {
    throw Error("Detail must skip distant text, not focused or visible placeholders or keyboard targets");
  }
  const svg = surface.querySelector(".otter-canvas-edges")!;
  const layer = center.parentElement!;
  const textChanges = new MutationObserver(() => {});
  textChanges.observe(layer, { subtree: true, attributeFilter: ["data-distant"] });
  const observer = new MutationObserver(() => {});
  observer.observe(svg, { subtree: true, childList: true, attributes: true });
  press("+");
  press("-");
  const zoomChanges = observer.takeRecords();
  press("ArrowRight");
  press("ArrowLeft");
  const panChanges = observer.takeRecords();
  observer.disconnect();
  const changes = textChanges.takeRecords();
  textChanges.disconnect();
  if (changes.length || layer.querySelectorAll("[data-distant]").length < 900) {
    throw Error(`Adjacent zoom churned the text window or retained distant layout: ${changes.length}`);
  }
  if (!zoomChanges.length || zoomChanges.some(change => change.type === "childList")) {
    throw Error("Adjacent detail zoom should update geometry without remounting SVG elements on this grid");
  }
  if (panChanges.length || !svg.isConnected) throw Error("A short pan rewrote the SVG overlay");
  const pan = [];
  for (let i = 0; i < 32; i++) pan.push(press("ArrowRight"));
  const revealed = node(538).getBoundingClientRect();
  if (node(538) !== distant || skipped(distant) || !skipped(center) || !node(538).firstChild ||
      revealed.left < bounds.left || revealed.right > bounds.right) {
    throw Error(`Pan did not reveal the expected node: ${revealed.left}, ${bounds.width}`);
  }
  const entered = [...wires()].some(wire => {
    if (beforePan.has(wire)) return false;
    const rect = wire.getBoundingClientRect();
    return rect.left > bounds.left && rect.right < bounds.right && rect.top > bounds.top && rect.bottom < bounds.bottom;
  });
  if (!entered) throw Error("Pan left the overlay at its original position");
  for (let i = 0; i < 32; i++) pan.push(press("ArrowLeft"));
  if (!skipped(distant) || skipped(center)) throw Error("Reverse pan left stale placeholder visibility");
  // Swap both keys and positions. An index-only cache would keep the exact
  // same flags while both surviving DOM buttons have crossed the window.
  const swapped = structuredClone(scene);
  const a = swapped.nodes[528], b = swapped.nodes[538];
  [a.x, b.x] = [b.x, a.x];
  [swapped.nodes[528], swapped.nodes[538]] = [b, a];
  render(swapped);
  if (!skipped(center) || skipped(distant) || node(528) !== center || node(538) !== distant) {
    throw Error("Live reorder applied placeholder flags to the wrong keys");
  }
  render(scene);
  if (!skipped(distant) || skipped(center) || document.activeElement !== first) {
    throw Error("Restoring a live snapshot lost focus or stale text flags survived");
  }
  press("+");
  press("-");
  await checkPreviews(scene, render, node);
  const toggle = [...surface.querySelectorAll("button")].find(b => b.textContent?.trim() === "Minimap")!;
  const moves = measureMinimap(scene, render, surface, toggle);
  flushSync(() => center.click());
  flushSync(() => toggle.click());
  if (surface.querySelectorAll(".otter-canvas-minimap line").length !== links.length ||
      surface.querySelectorAll(".otter-canvas-minimap__edge--active").length !== 32 ||
      !wires()[wires().length - 1].querySelector(".otter-canvas-edge--active")) {
    throw Error("Culling changed selection or minimap topology");
  }
  press("Home");
  const restored = checkCanvasWires(surface);
  if (layer.querySelector("[data-distant]")) throw Error("Fit left distant flags on visible nodes");
  if (restored.total !== links.length || !node(0).firstChild || restored.active !== 32) {
    throw Error("Incomplete restored overview");
  }
  flushSync(() => center.click());
  flushSync(() => toggle.click());
  const switching = await measureSelection(surface, center, node(560));
  const selected = await checkLargeSelection(surface, center, press, scene, render);
  root.unmount();
  const calls = checkProjection(scene);
  return `PASS ${elements} ${percentile(zoom, .5)} ${percentile(pan, .5)} ${percentile(pan, .95)} ${moves} ${calls} ${overview} ${selected} ${switching} ${detail} ${mid}`;
}

run().then(finish, e => finish(String(e)));
function finish(body: string) { void network("/result", { method: "POST", body }); }
