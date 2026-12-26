// npm run test:account-browser -- canvas-overview. Isolate the live SVG overlay
// from node previews and minimap work. Frame intervals are diagnostic, not a gate.
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { OtterCanvasGraphOverlay } from "../src/components/otter/OtterCanvasGraphOverlay";
import { viewportLayout } from "../src/services/otterCanvas/layout";
import { projectCanvasPortOverlays } from "../src/services/otterCanvas/ports";
import { includesPort, includesWire, sceneWindow } from "../src/services/otterCanvas/sceneWindow";
import { canvasGrid } from "./canvas-grid";
import { checkCanvasWires } from "./canvas-wire-checks";
import { checkPortBatches } from "./canvas-port-checks";
import "../src/styles/otter-canvas-surface.css";
import "../src/styles/accessibility.css";

function median(values: number[]) {
  return values.sort((a, b) => a - b)[Math.floor(values.length / 2)].toFixed(3);
}

async function run() {
  const { scene, ids, links } = canvasGrid();
  const host = document.getElementById("root")!;
  host.style.cssText = "position:relative;width:800px;height:520px;overflow:hidden;--loom-theme-accent:#a3e635";
  const root = createRoot(host);
  const clip = sceneWindow(null, 0, 0, 800, 520);
  const layout = (scale: number) => viewportLayout(scene, { scale, offsetX: -400 / scale, offsetY: -260 / scale });
  // Production zoom holds the scene origin fixed and pans its parent layer.
  const fit = layout(.1375);
  const zoom = (scale: number) => viewportLayout(scene, { scale, offsetX: fit.worldOriginX, offsetY: fit.worldOriginY });
  const views = [fit, zoom(.16)];
  const none = new Set<string>(), row = new Set(ids.slice(512, 544));
  const render = (view: typeof views[number], highlighted = none, region = clip, edges = scene.edges) => flushSync(() => root.render(
    <OtterCanvasGraphOverlay layout={view} edges={edges} surfaceWidth={800} surfaceHeight={520}
      selectedNodeId={highlighted.size ? ids[528] : null} highlighted={highlighted} clip={region} />,
  ));
  const count = (selector: string) => host.querySelectorAll(selector).length;
  render(views[0]);
  const paths = [...host.querySelectorAll("path")];
  const filtered = paths.filter(path => getComputedStyle(path).filter !== "none").length;
  const batches = checkPortBatches(host);
  if (batches.total !== 2048 || batches.groups !== 128 || checkCanvasWires(host).total !== links.length) {
    throw Error("Overview lost a port or directional wire");
  }
  // 31 batches of 32 (stroke + arrows) and the single crossing link.
  if (filtered || paths.length !== 2 * batches.groups + 63) throw Error(`Expensive overview: ${paths.length} paths, ${filtered} filters`);
  const crossing = [...host.querySelectorAll(".otter-canvas-edge")].at(-1)!;
  const original = crossing.getAttribute("d");
  // Count actual DOM work separately from the timed loop. Include child removals
  // so remounting the SVG cannot masquerade as fewer attribute updates.
  const changes: MutationRecord[] = [];
  const observer = new MutationObserver(records => changes.push(...records));
  observer.observe(host, { attributes: true, childList: true, subtree: true });
  render(views[1]);
  await Promise.resolve();
  observer.disconnect();
  if (changes.some(change => change.type === "childList")) throw Error("Zoom remounted overlay children");
  const transforms = changes.filter(change => change.attributeName === "transform").length;
  if (transforms !== batches.groups || changes.length !== paths.length || !changes.every(({ target, attributeName }) =>
    (target instanceof SVGPathElement && attributeName === "d") ||
    (target instanceof SVGGElement && target.matches(".otter-canvas-port") && attributeName === "transform"))) {
    throw Error(`Unexpected zoom mutations: ${changes.length}, including ${transforms} translations`);
  }
  const checkGeometry = (view: typeof views[number], links = scene.edges) => {
    const { ports, wires } = projectCanvasPortOverlays(view, links, none, false);
    const groups = host.querySelectorAll(".otter-canvas-port");
    checkCanvasWires(host, wires);
    if (host.querySelector("[data-batches]")) {
      checkPortBatches(host, ports);
      return;
    }
    if (groups.length !== ports.length) throw Error("Port projection changed");
    const origin = host.getBoundingClientRect();
    for (const i of [0, 1, 1024, 1025, 1056, 1057, 2046, 2047]) {
      const port = ports[i], group = groups[i];
      const badge = group.querySelector("path")!.getBoundingClientRect();
      const socket = group.querySelector("circle")!.getBoundingClientRect();
      const tip = port.side === "output" ? badge.right : badge.left;
      if (group.querySelector("title")?.textContent !== port.label ||
          Math.abs(tip - origin.left - port.wireTip.x) > .01 ||
          Math.abs(badge.top + badge.height / 2 - origin.top - port.wireTip.y) > .01 ||
          Math.abs(socket.left + socket.width / 2 - origin.left - port.socketCx) > .01 ||
          Math.abs(socket.top + socket.height / 2 - origin.top - port.socketCy) > .01 ||
          Math.abs(socket.width / 2 - port.socketRadius) > .01) throw Error(`Misaligned port ${i}`);
    }
  };
  checkGeometry(views[1]);
  // Hit-test an actual round cap, not just its path string or bounding box.
  const hitSocket = (view: typeof fit) => {
    const port = projectCanvasPortOverlays(view, scene.edges, none, false).ports[1057];
    const origin = host.getBoundingClientRect();
    const sockets = host.querySelectorAll<SVGElement>(".otter-canvas-port__socket");
    sockets.forEach(socket => socket.style.pointerEvents = "visiblePainted");
    const hit = document.elementFromPoint(origin.left + port.socketCx, origin.top + port.socketCy);
    sockets.forEach(socket => socket.style.pointerEvents = "");
    if (!hit?.matches(".otter-canvas-port--output .otter-canvas-port__socket")) throw Error("Missing painted socket");
  };
  hitSocket(views[1]);
  // Vertical moves should translate every row (including singleton groups)
  // without rebuilding any badge or socket path.
  const verticalView = zoom(.16);
  for (const node of verticalView.nodes) node.y += 2;
  const vertical = new MutationObserver(() => {});
  vertical.observe(host.querySelector("[data-batches]")!, { subtree: true, childList: true, attributes: true });
  render(verticalView);
  const translations = vertical.takeRecords();
  vertical.disconnect();
  if (translations.length !== batches.groups || translations.some(change =>
      change.attributeName !== "transform" || !(change.target instanceof SVGGElement))) {
    throw Error(`Unexpected vertical port mutations: ${translations.length}`);
  }
  checkGeometry(verticalView);
  hitSocket(verticalView);
  // Distinct labels cannot be combined. The original percentage translations
  // should still update the entire layer with only two attribute writes.
  const separate = (view: typeof fit) => ({ ...view, nodes: view.nodes.map((node, i) => ({ ...node,
    inputPorts: [{ id: "image", label: `Label ${i}`, connected: false, point: { x: 0, y: scene.nodes[i].y + 40 } }],
  })) });
  render(separate(views[0]));
  const individual = separate(views[1]);
  const separateChanges = new MutationObserver(() => {});
  separateChanges.observe(host, { attributes: true, childList: true, subtree: true });
  render(individual);
  const records = separateChanges.takeRecords();
  separateChanges.disconnect();
  if (count("circle") !== 2048 || records.length !== 65 || records.filter(r => r.target instanceof SVGSVGElement &&
      (r.attributeName === "width" || r.attributeName === "height")).length !== 2) throw Error("Fragmented port regression");
  checkGeometry(individual);
  hitSocket(individual);
  // Cross the mode boundary without switching to batches or replacing the groups.
  const individualSocket = host.querySelector("circle")!;
  const absolute = separate(zoom(.5));
  render(absolute, none, null);
  checkGeometry(absolute);
  render(individual);
  checkGeometry(individual);
  if (host.querySelector("circle") !== individualSocket) throw Error("Port remounted across individual modes");
  const recentered = layout(.16);
  render(recentered);
  checkGeometry(recentered);
  for (const scale of [.05, .13783, .31729, .498, .13783]) {
    const anchored = zoom(scale);
    anchored.nodes[512].inputPorts = [{ id: "image", label: "Clamped", point: { x: -2400, y: -6 }, connected: true }];
    render(anchored, none, null);
    checkGeometry(anchored);
  }
  render(views[0]);
  // Distinct fractional scales expose string conversion costs hidden by the
  // two repeating views. Measure only synchronous commits, not DOM readback.
  const sweep: number[] = [], sizes: number[] = [];
  for (let i = 0; i < 66; i++) {
    const view = zoom(.12 + .055 * i / 66);
    const start = performance.now();
    render(view);
    if (i >= 12) {
      sweep.push(performance.now() - start);
      sizes.push([...host.querySelectorAll("path")].reduce((n, p) => n + p.getAttribute("d")!.length, 0));
    }
    if (i === 65) checkGeometry(view);
    if (i % 13 === 0) await new Promise(requestAnimationFrame);
  }
  const pathChars = Number(median(sizes));
  if (pathChars > 235000) throw Error(`Excessive SVG path data: ${pathChars} characters`);
  // Measure all-selected zoom with distinct scales too. The keyboard test
  // alternates two views, which can hide the cost of building new geometry.
  const all = new Set(ids), selectedSweep: number[] = [];
  for (let i = 0; i < 66; i++) {
    const view = zoom(.12 + .055 * i / 66);
    const start = performance.now();
    render(view, all);
    if (i >= 12) selectedSweep.push(performance.now() - start);
    if (i === 0 || i === 65) {
      const projected = projectCanvasPortOverlays(view, scene.edges, all, true);
      checkCanvasWires(host, projected.wires);
      checkPortBatches(host, projected.ports);
    }
    if (i % 13 === 0) await new Promise(requestAnimationFrame);
  }
  // Move every anchor off the grid so adjacent badges within one batch no
  // longer share a vertical position. Keep the general path in the benchmark.
  const scattered: number[] = [];
  for (let i = 0; i < 66; i++) {
    const view = zoom(.12 + .055 * i / 66);
    for (const [j, node] of view.nodes.entries()) {
      node.x += ((j * 317 + i) % 1031) / 2048;
      node.y += ((j * 719 + i) % 1031) / 2048;
    }
    const start = performance.now();
    render(view, none, null);
    if (i >= 12) scattered.push(performance.now() - start);
    if (i === 0 || i === 65) checkGeometry(view);
    if (i % 13 === 0) await new Promise(requestAnimationFrame);
  }
  render(views[0]);
  checkGeometry(views[0]);
  const commits: number[] = [], intervals: number[] = [];
  await new Promise(requestAnimationFrame);
  for (let i = 0; i < 25; i++) {
    const start = performance.now();
    render(views[(i + 1) % 2]);
    const committed = performance.now();
    await new Promise(requestAnimationFrame);
    if (i >= 4) {
      commits.push(committed - start);
      intervals.push(performance.now() - start);
    }
  }
  const resized = layout(.38);
  resized.nodes[0].minified = true;
  resized.nodes[512].height = 64;
  resized.nodes[25].y += 73;
  resized.nodes[25].x -= 320;
  render(resized, none, null);
  checkGeometry(resized);
  render(views[0]);
  // Links 496..526 split batches 15 and 16; the singleton crossing is also
  // selected. Other wire groups must survive the shift in DOM indices untouched.
  const unaffected = [...host.querySelectorAll(".otter-canvas-wire-group")]
    .filter((_, i) => i !== 15 && i !== 16 && i !== 31);
  const recolor = new MutationObserver(() => {});
  recolor.observe(host.querySelector("[data-batches]")!, { subtree: true, attributes: true, attributeFilter: ["d", "transform"] });
  for (const group of unaffected) recolor.observe(group, { subtree: true, attributes: true, childList: true });
  render(views[0], row);
  const rewritten = recolor.takeRecords().length;
  recolor.disconnect();
  if (rewritten || unaffected.some(group => !group.isConnected)) {
    throw Error(`Selection touched unrelated wires or port geometry: ${rewritten} mutations`);
  }
  checkCanvasWires(host, projectCanvasPortOverlays(views[0], scene.edges, row, true).wires);
  if (count('.otter-canvas-edge--active[marker-end="url(#otter-canvas-arrow-active)"]') !== 32 ||
      count(".otter-canvas-edge-halo--active") !== 32 || count(".otter-canvas-edge-flow--active") !== 32 ||
      checkPortBatches(host, projectCanvasPortOverlays(views[0], scene.edges, row, true).ports).active !== 62) {
    throw Error("Selection lost directional cues");
  }
  const flow = host.querySelector(".otter-canvas-edge-flow--active")!;
  // 31 formerly batched links gain three paths each, the singleton gains two.
  if (!crossing.classList.contains("otter-canvas-edge--active") || crossing.getAttribute("d") !== original ||
      count("path") !== paths.length + 95 || getComputedStyle(crossing).filter !== "none" ||
      getComputedStyle(host.querySelector(".otter-canvas-port--active .otter-canvas-port__badge")!).filter !== "none" ||
      (getComputedStyle(flow).animationName !== "none") !== matchMedia("(prefers-reduced-motion: no-preference)").matches) {
    throw Error("Selection replaced or blurred the wire, or changed the motion preference");
  }
  // Eight complete rows, the crossing link and six more links = 255. One
  // additional link changes the decoration budget without moving any endpoint.
  const near = new Set(ids.slice(512, 775)), bulk = new Set(ids.slice(512, 776));
  for (const selected of [near, bulk, near]) {
    render(views[0], selected);
    const detailed = selected === near;
    const painted = checkCanvasWires(host, projectCanvasPortOverlays(views[0], scene.edges, selected, true).wires);
    const layers = crossing.parentElement!.querySelectorAll("path");
    if (!crossing.isConnected || crossing.getAttribute("d") !== original ||
        painted.active !== (detailed ? 255 : 256) ||
        count(".otter-canvas-edge-flow--active") !== (detailed ? 255 : 0) ||
        layers.length !== (detailed ? 3 : 1) || [...layers].some(path => path.getAttribute("d") !== original)) {
      throw Error("Crossing the flow budget left stale decorations or lost geometry");
    }
  }
  render(views[0]);
  if (!crossing.isConnected || count("path") !== paths.length || count(".otter-canvas-edge--active")) {
    throw Error("Deselection left stale decorations");
  }
  // Recoloring whole batches changes arrow size even at identical endpoints.
  render(views[0], all);
  checkCanvasWires(host, projectCanvasPortOverlays(views[0], scene.edges, all, true).wires);
  render(views[0]);
  checkGeometry(views[0]);
  // The two adjacent links straddle a batch boundary. Only one batch has a
  // new target, so update two strokes, one arrow path and two badge/socket pairs.
  const move = layout(.1375);
  move.nodes[528].x += 3;
  const delta: MutationRecord[] = [];
  const moved = new MutationObserver(records => delta.push(...records));
  moved.observe(host, { subtree: true, attributes: true, childList: true });
  render(move);
  await Promise.resolve();
  moved.disconnect();
  if (delta.length !== 7 || delta.some(change => change.attributeName !== "d") ||
      delta.filter(change => (change.target as Element).closest(".otter-canvas-port")).length !== 4) {
    throw Error(`Local move: ${delta.length} mutations`);
  }
  checkGeometry(move);
  // The first anchors still align. Do not reuse their row for a later outlier.
  const uneven = layout(.1375);
  uneven.nodes[542].y += .375;
  render(uneven);
  checkGeometry(uneven);
  render(views[0]);
  checkGeometry(views[0]);
  // A keyed reorder changes the association between DOM indices and slots.
  const reordered = layout(.1375);
  reordered.nodes.reverse();
  const reversed = [...scene.edges].reverse();
  render(reordered, none, clip, reversed);
  checkGeometry(reordered, reversed);
  render(views[0]);
  checkGeometry(views[0]);

  const checkDetail = () => {
    if (count('.otter-canvas-port[transform], .otter-canvas-port[style*="transform"]')) {
      throw Error("Detail kept overview translations");
    }
    const wires = count(".otter-canvas-wire-group");
    const halos = count(".otter-canvas-edge-halo"), flows = count(".otter-canvas-edge-flow");
    if (!wires || halos !== wires || flows !== wires) {
      throw Error(`Detail mode: ${wires} wires, ${halos} halos, ${flows} flows`);
    }
    for (const selector of [".otter-canvas-edge", ".otter-canvas-port__badge"]) {
      if (getComputedStyle(host.querySelector(selector)!).filter === "none") throw Error(`No shadow on ${selector}`);
    }
  };
  // A sparse edge of the same graph should restore detail without a scale change.
  render(views[0], none, sceneWindow(null, 880, 0, 800, 520));
  checkDetail();
  render(views[0]);
  if (count("path") !== paths.length) throw Error("Returning from a sparse region kept stale paths");
  // An unclipped graph isolates the zoom threshold from viewport culling.
  const detail = layout(.5);
  render(detail, none, null);
  checkDetail();
  checkGeometry(detail);
  render(views[0], none, null);
  checkGeometry(views[0]);
  if (!crossing.isConnected || crossing.getAttribute("d") !== original || count("path") !== paths.length ||
      getComputedStyle(host.querySelector(".otter-canvas-port__badge")!).filter !== "none") {
    throw Error("Returning to fit lost a wire or retained a zoomed-in shadow");
  }
  // Compare the cropped layer against the full public projection, including a
  // through-wire with both endpoints outside and paths revealed by a later pan.
  const close = [layout(2), layout(2.2)];
  const checkClip = (region: NonNullable<typeof clip>, view = close[0]) => {
    render(view, none, region);
    const { wires, ports } = projectCanvasPortOverlays(view, scene.edges, none, false);
    const kept = ports.filter(port => includesPort(region, port));
    const markers = host.querySelectorAll(".otter-canvas-port");
    if (markers.length !== kept.length) throw Error("Culling removed a potential label");
    let labelsOnly = 0;
    markers.forEach((group, i) => {
      const port = kept[i];
      const label = group.querySelector("text");
      if (group.querySelector("title")?.textContent !== port.label || Boolean(label) !== port.showLabel ||
          (label && (label.textContent !== port.label || Number(label.getAttribute("x")) !== port.labelX ||
            Number(label.getAttribute("y")) !== port.labelY))) throw Error(`Lost or moved label ${i}`);
      const badge = group.querySelector("path"), socket = group.querySelector("circle");
      if (port.socketCx < region.left || port.socketCx > region.right) {
        if (!label || badge || socket) throw Error(`Distant port ${i} should only retain its label`);
        labelsOnly++;
      } else if (badge?.getAttribute("d") !== port.pathD || !socket ||
          Number(socket.getAttribute("cx")) !== port.socketCx || Number(socket.getAttribute("cy")) !== port.socketCy ||
          Number(socket.getAttribute("r")) !== port.socketRadius) {
        throw Error(`Missing or stale badge after pan: ${i}`);
      }
    });
    if (!labelsOnly || labelsOnly === kept.length) throw Error("Expected both full ports and distant labels");
    const expected = wires.filter(wire => includesWire(region, wire));
    const groups = host.querySelectorAll(".otter-canvas-wire-group");
    if (!expected.length || expected.length >= links.length / 10 || groups.length !== expected.length ||
        !crossing.isConnected || crossing.getAttribute("d") !== wires[wires.length - 1].d) {
      throw Error(`Incorrect through-wire or clip: ${groups.length} groups, expected ${expected.length}`);
    }
    groups.forEach((group, i) => {
      const layers = group.querySelectorAll("path");
      if (layers.length !== 3 || [...layers].some(p => p.getAttribute("d") !== expected[i].d)) {
        throw Error(`Misaligned detail layers on ${expected[i].id}`);
      }
    });
    return groups.length;
  };
  const mounted = checkClip(clip!);
  if (mounted !== 17) throw Error(`Unexpected 2x wire count: ${mounted}`);
  // Clip-only changes can remove and then recreate a badge at unchanged coordinates.
  const leftPort = projectCanvasPortOverlays(close[0], scene.edges, none, false).ports[526 * 2 + 1];
  if (!leftPort.showLabel || leftPort.socketCx <= clip!.left) throw Error("Missing left clip fixture");
  checkClip({ ...clip!, left: leftPort.socketCx + .25 });
  checkClip(clip!);
  const detailMove = layout(2);
  detailMove.nodes[528].y += 3.75;
  const writes = new MutationObserver(() => {});
  writes.observe(host, { subtree: true, attributes: true, childList: true });
  checkClip(clip!, detailMove);
  const edits = writes.takeRecords().filter(record => (record.target as Element).closest(".otter-canvas-port"));
  writes.disconnect();
  if (edits.map(edit => edit.attributeName).sort().join() !== "cy,cy,d,d,y") {
    throw Error(`Vertical move touched unrelated port geometry: ${edits.map(edit => edit.attributeName)}`);
  }
  // Exchange keys while retaining both slots' screen coordinates. Previous
  // slot geometry alone cannot identify the moved DOM elements.
  const exchanged = structuredClone(detailMove);
  const a = exchanged.nodes[528], b = exchanged.nodes[529];
  [a.id, b.id] = [b.id, a.id];
  checkClip(clip!, exchanged);
  checkClip(clip!);
  render(views[0], all);
  render(close[0], all);
  if (count(".otter-canvas-edge-flow--active") !== mounted || count(".otter-canvas-edge-halo--active") !== mounted ||
      [...host.querySelectorAll(".otter-canvas-wire-group path")].some(path => !path.getAttribute("d"))) {
    throw Error("A large selection suppressed detail after zooming in");
  }
  checkClip(sceneWindow(null, 1200, 0, 800, 520)!);
  checkClip(clip!);
  // Moving only an offscreen endpoint still changes the visible cubic. Keep
  // the same selected DOM path and update all three layers together.
  render(close[0], row);
  const selectedD = crossing.getAttribute("d");
  const shifted = layout(2);
  shifted.nodes[543].y += 15;
  render(shifted, row);
  const updated = projectCanvasPortOverlays(shifted, scene.edges, row, true).wires[links.length - 1];
  const layers = crossing.parentElement!.querySelectorAll("path");
  if (!crossing.isConnected || !crossing.classList.contains("otter-canvas-edge--active") ||
      updated.d === selectedD || layers.length !== 3 || [...layers].some(p => p.getAttribute("d") !== updated.d)) {
    throw Error("Stale highlighted through-wire after offscreen endpoint move");
  }
  checkClip(clip!);
  const cropped: number[] = [];
  for (let i = 0; i < 55; i++) {
    const start = performance.now();
    render(close[(i + 1) % 2]);
    if (i >= 10) cropped.push(performance.now() - start);
  }
  root.unmount();
  return `PASS ${paths.length} ${filtered} ${changes.length} ${median(commits)} ${median(intervals)}`
    + ` ${mounted} ${median(cropped)} ${pathChars} ${median(sweep)} ${median(scattered)} ${median(selectedSweep)}`;
}

run().then(finish, error => finish(String(error)));
function finish(body: string) { void fetch("/result", { method: "POST", body }); }
