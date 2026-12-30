import { useState } from "react";
import { createRoot } from "react-dom/client";
import App from "../src/App";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { appToastSubscribers, type AppToastEntry } from "../src/components/feedback/AppFeedback";
import { OtterCanvasThumbnail, type WorkflowArtCreationRequest } from "../src/components/otter/OtterCanvasThumbnail";
import { LIVE_WORKFLOW_ID } from "../src/components/otter/otterCanvasThumbnailModel";
import { setLanguage } from "../src/i18n/index";
import { DEFAULT_LIVE_CANVAS_TARGET } from "../src/services/otterCanvas";
import { setNativeDisplayVisible } from "../src/services/displayPolling";
import { artNode, ioSnapshot } from "../src/services/otterCanvas.test-fixtures";
import type { LoomToolDefinition } from "../src/services/loomApi";
import "../src/styles/otter-canvas-controls.css";
import "../src/styles/otter-canvas-surface.css";

setLanguage("en");
const network = window.fetch.bind(window);
const timers: Window = window;
const realInterval = timers.setInterval.bind(timers);
const realClear = timers.clearInterval.bind(timers);
const polls = new Map<number, { ms: number; tick: () => void }>();
let timerId = -1;
timers.setInterval = (fn, ms, ...args) => {
  if ((ms !== 1500 && ms !== 4000) || typeof fn !== "function") return realInterval(fn, ms, ...args);
  const id = timerId--;
  polls.set(id, { ms, tick: () => fn(...args) });
  return id;
};
timers.clearInterval = id => { if (id === undefined || !polls.delete(id)) realClear(id); };
const tickPoll = (ms: number) => {
  const matching = [...polls.values()].filter(p => p.ms === ms);
  if (matching.length !== 1) throw Error(`Expected one ${ms} ms timer; got ${matching.length}`);
  matching[0].tick();
};

function barrier() {
  let release!: () => void;
  const wait = new Promise<void>(resolve => { release = resolve; });
  return { wait, release };
}
const frozen = barrier(), sources = barrier(), remote = barrier(), switchedList = barrier();
const calls = { frozen: 0, sources: 0, remote: 0, selected: 0, switchedList: 0 };
const writes: Array<{ path: string; method: string; body: string }> = [];
const artRequests: WorkflowArtCreationRequest[] = [];
const notices: AppToastEntry[] = [];
appToastSubscribers.add(entry => notices.push(entry));
let holdSources = false;
const graph = (id: string) => {
  const snapshot = ioSnapshot([id], []);
  snapshot.nodes.push(artNode("op", "shared", "local/filter", [], { level: id === "atlas-node" ? "atlas-value" : "birch-value" }));
  return { ...snapshot, revision: "same-revision" };
};
const tools: LoomToolDefinition[] = [{ id: "local/filter", name: "Filter", params: [{ id: "level", name: "level" }] }];
const ids = ["atlas", "birch"];
window.fetch = async (input, init) => {
  const path = String(input);
  if (!path.includes("/v1/")) return network(input, init);
  const method = init?.method ?? "GET";
  if (method !== "GET") {
    writes.push({ path, method, body: String(init?.body) });
    return Response.json({});
  }
  if (path.endsWith("/workflows")) {
    const otherDaemon = path.startsWith("/other/");
    if (otherDaemon) { calls.switchedList++; await switchedList.wait; }
    return Response.json({ workflows: (otherDaemon ? ["cedar"] : ids).map(id => ({ id, name: id, nodeCount: 1, savedAt: 1 })) });
  }
  if (path.endsWith("/workflows/atlas")) return Response.json(graph("atlas-node"));
  if (path.endsWith("/workflows/birch")) {
    calls.frozen++; await frozen.wait; return Response.json(graph("birch-node"));
  }
  if (path.endsWith("/sources")) {
    calls.sources++;
    if (holdSources) await sources.wait;
    return Response.json({ devices: [DEFAULT_LIVE_CANVAS_TARGET, "device:remote", "device:new"].map(id =>
      ({ id, deviceId: id, name: id, isLocal: id === DEFAULT_LIVE_CANVAS_TARGET, online: true, nodeCount: 1 })) });
  }
  if (path.endsWith("?target=device%3Aremote&ifCanvasToken=initial")) {
    calls.remote++; await remote.wait; return Response.json(graph("late-remote-node"));
  }
  if (path.endsWith("?target=device%3Anew&ifCanvasToken=initial")) {
    calls.selected++;
    return Response.json({ snapshot: graph("new-target-node"), canvasToken: "a".repeat(64) });
  }
  if (path.endsWith(`?target=device%3Anew&ifCanvasToken=${"a".repeat(64)}`)) {
    calls.selected++;
    return Response.json({ unchanged: true });
  }
  throw Error(`Unexpected daemon read: ${path}`);
};

function Fixture() {
  const [baseUrl, setBaseUrl] = useState("/first");
  return <><button id="switch-daemon" onClick={() => setBaseUrl("/other")}>Switch daemon</button>
    <OtterCanvasThumbnail snapshot={null} error={null} baseUrl={baseUrl} tools={tools}
      onCreateWorkflowArt={request => artRequests.push(request)} /></>;
}
const workflow = ".otter-canvas-workflow-select select";
const target = ".otter-canvas-target-select select";
const hasNode = (id: string) => !!document.querySelector(`.otter-canvas-node[data-node-id="${id}"]`);
const action = (name: string) => [...document.querySelectorAll("button")].find(b => b.textContent?.trim() === name);
const choose = (selector: string, value: string) => {
  const select = document.querySelector<HTMLSelectElement>(selector)!;
  select.value = value;
  if (select.value !== value) throw Error(`Missing option ${value}`);
  select.dispatchEvent(new Event("change", { bubbles: true }));
};
const check = (condition: unknown, message: string) => { if (!condition) throw Error(message); };
const tick = () => new Promise(resolve => setTimeout(resolve, 0));
async function until(condition: () => unknown, message: string) {
  const end = performance.now() + 5000;
  while (!condition()) {
    const failure = notices.find(n => n.level === "error");
    check(!failure, `${message}: ${failure?.text}`);
    check(performance.now() < end, message);
    await tick();
  }
}

async function checkCanvasPan() {
  const ids = Array.from({ length: 64 }, (_, i) => `pin-${i}`);
  const snapshot = ioSnapshot(ids, ids.slice(1).map((id, i) => [ids[i], id]));
  snapshot.bounds = { x: -400, y: 120, width: 1200, height: 800 };
  snapshot.nodes.forEach((node, i) => {
    node.x = -400 + (i % 8) * 150;
    node.y = 120 + Math.floor(i / 8) * 100;
  });
  const root = createRoot(document.getElementById("root")!);
  const render = (graph: typeof snapshot) => root.render(<LoomUiProvider><div style={{ width: 800, height: 600 }}>
    <OtterCanvasThumbnail snapshot={graph} baseUrl="/first" error={null} />
  </div></LoomUiProvider>);
  render(snapshot);
  await until(() => hasNode(ids[0]), "pan fixture did not mount");
  const surface = document.querySelector<HTMLElement>(".otter-canvas-surface")!;
  const key = (key: string) => surface.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  action("Minimap")!.click();
  await until(() => surface.querySelectorAll(".otter-canvas-minimap line").length === 63, "missing minimap edges");
  key("Home");
  await new Promise(requestAnimationFrame);
  await new Promise(requestAnimationFrame);
  const node = surface.querySelector<HTMLButtonElement>(".otter-canvas-node")!;
  const wire = surface.querySelector(".otter-canvas-wire-group path")!;
  const view = surface.querySelector(".otter-canvas-minimap__view")!;
  const before = [node, wire, view].map(el => el.getBoundingClientRect());
  const changes: MutationRecord[] = [];
  const observer = new MutationObserver(records => changes.push(...records));
  observer.observe(surface, { subtree: true, attributes: true, childList: true });
  key("ArrowRight");
  await until(() => view.getBoundingClientRect().left > before[2].left, "minimap did not follow pan");
  observer.disconnect();
  for (const [i, el] of [node, wire].entries()) {
    const after = el.getBoundingClientRect();
    check(Math.abs(after.left - before[i].left + 48) < 0.1 && Math.abs(after.top - before[i].top) < 0.1,
      `node/wire ${i} did not pan by 48px`);
  }
  check(changes.length <= 3 && changes.every(change => change.target === view ||
    change.target === surface.querySelector(".otter-canvas-scene")), `pan rewrote the graph: ${changes.length} DOM mutations`);
  key("+");
  await until(() => node.getBoundingClientRect().width > before[0].width &&
    wire.getBoundingClientRect().width > before[1].width, "zoom did not update graph geometry");
  node.click();
  await until(() => surface.querySelectorAll(".otter-canvas-edge--active").length === 63 &&
    surface.querySelectorAll(".otter-canvas-minimap__edge--active").length === 63, "stale graph selection");
  const selectedX = node.getBoundingClientRect().left;
  render({
    ...snapshot,
    nodes: snapshot.nodes.map((n, i) => i === 0 ? { ...n, x: n.x + 40 } : n),
    edges: snapshot.edges.slice(1),
  });
  await until(() => node.getBoundingClientRect().left > selectedX &&
    surface.querySelectorAll(".otter-canvas-wire-group").length === 62 &&
    surface.querySelectorAll(".otter-canvas-minimap line").length === 62,
  "same-revision snapshot did not replace cached geometry");
  root.unmount();
}

// Mount the shell too: a standalone thumbnail cannot detect a second default-target timer in App.
async function checkAppPolling() {
  const root = createRoot(document.getElementById("root")!);
  const fixtureFetch = window.fetch;
  const token = "b".repeat(64);
  const local: string[] = [];
  let ready = false, offline = false, removed = false, malformed = false;
  window.fetch = async (input, init) => {
    const url = new URL(String(input), location.origin);
    if (url.pathname === "/health" && offline) return Response.json({}, { status: 503 });
    if (malformed && url.pathname === "/v1/hook-bridge/canvas/sources") return Response.json({ devices: null });
    if (removed && url.pathname === "/v1/hook-bridge/canvas/sources") {
      return Response.json({ devices: [], desktops: [] });
    }
    if (url.pathname === "/v1/hook-bridge/canvas" && !url.searchParams.has("target")) {
      const cursor = url.searchParams.get("ifCanvasToken") ?? "";
      local.push(cursor);
      if (cursor === token) return Response.json({ unchanged: true });
      return Response.json({ snapshot: graph("local-node"), canvasToken: token });
    }
    if (url.pathname.startsWith("/v1/hook-bridge/canvas")) return fixtureFetch(input, init);
    if (url.pathname === "/v1/settings") ready = true;
    return Response.json({ running: true, capabilities: [], servers: [], tools: [], arts: [], workflows: [] });
  };
  // Drive one minute of periodic ticks without waiting for wall-clock timers.
  async function sample() {
    const first = [local.length, calls.selected, calls.sources];
    for (let ms = 500; ms <= 60_000; ms += 500) {
      for (const poll of [...polls.values()]) if (ms % poll.ms === 0) poll.tick();
      if (ms % 1500 === 0 || ms % 4000 === 0) await tick();
    }
    return [local.length - first[0], calls.selected - first[1], calls.sources - first[2]];
  }
  try {
    root.render(<LoomUiProvider><App /></LoomUiProvider>);
    await until(() => ready, "Shell did not come online");
    await tick();
    const beforeCanvas = local.length;
    document.querySelector<HTMLButtonElement>('[data-testid="nav-otter-bridge"]')!.click();
    await until(() => hasNode("local-node") && document.querySelector(`${target} option[value="device:new"]`),
      "Default live canvas did not load");
    const live = await sample();
    choose(target, "device:new");
    await until(() => hasNode("new-target-node"), "Targeted canvas did not load in shell");
    const targeted = await sample();
    choose(workflow, "atlas");
    await until(() => hasNode("atlas-node"), "Frozen workflow did not load in shell");
    const saved = await sample();
    check(beforeCanvas === 0 && live.join() === "40,0,15" && targeted.join() === "0,40,15" && saved.join() === "0,0,0",
      `Unexpected canvas reads: ${JSON.stringify({ beforeCanvas, live, targeted, saved })}`);
    choose(workflow, LIVE_WORKFLOW_ID);
    await until(() => hasNode("new-target-node") && !!document.querySelector(target), "Remote target was lost");
    const beforeReturn = local.length;
    choose(target, DEFAULT_LIVE_CANVAS_TARGET);
    await until(() => local.length === beforeReturn + 1 && hasNode("local-node"), "Default target did not catch up");
    check(local[0] === "initial" && local.slice(1).every(cursor => cursor === token), "Default cursor was discarded");
    choose(target, "device:new");
    await until(() => hasNode("new-target-node"), "Remote target did not resume");
    malformed = true;
    tickPoll(4000);
    await tick();
    check(hasNode("new-target-node") && local.length === beforeReturn + 1, "Bad discovery switched targets");
    malformed = false;
    removed = true;
    tickPoll(4000);
    await until(() => hasNode("local-node") && local.length === beforeReturn + 2, "Removed target did not fall back");
    check(polls.size === 2, "Fallback left duplicate timers");
    const refresh = () => document.querySelector<HTMLButtonElement>(".loom-window-control--refresh")!.click();
    offline = true;
    refresh();
    await until(() => polls.size === 0, "Offline shell kept polling");
    check(hasNode("local-node"), "Going offline discarded the last canvas");
    offline = false;
    refresh();
    await until(() => polls.size === 2 && local.length === beforeReturn + 3, "Reconnect did not refresh exactly once");
    check(local.at(-1) === "initial", "New daemon session reused a prior cursor");
  } finally {
    root.unmount();
    window.fetch = fixtureFetch;
  }
  check(!polls.size, "Shell leaked canvas timers");
}

async function run() {
  const root = createRoot(document.getElementById("root")!);
  root.render(<LoomUiProvider><Fixture /></LoomUiProvider>);
  await until(() => document.querySelector(`${workflow} option[value="atlas"]`), "workflow list did not load");
  choose(workflow, "atlas");
  await until(() => hasNode("atlas-node"), "first workflow did not load");
  action("Parameters")!.click();
  const fieldSelector = ".otter-canvas-param-expose__row input:not([type=checkbox])";
  await until(() => document.querySelector<HTMLInputElement>(fieldSelector)?.value === "atlas-value", "A editor did not open");
  const checkbox = document.querySelector<HTMLInputElement>(".otter-canvas-param-expose__row input[type=checkbox]")!;
  checkbox.click();
  await until(() => document.querySelector<HTMLInputElement>(fieldSelector)?.disabled === true, "A exposure was not saved");
  action("Confirm")!.click();
  await until(() => !document.querySelector('[role="dialog"]'), "A editor did not close");
  choose(workflow, "birch");
  await until(() => calls.frozen > 0, "second workflow read did not start");
  check(!hasNode("atlas-node") && action("Create Art")?.disabled && action("Send to desktop")?.disabled,
    "pending workflow B displayed actionable workflow A data");
  action("Create Art")!.click(); action("Send to desktop")!.click();
  check(writes.length === 0, "pending workflow sent a mutation");
  frozen.release();
  await until(() => hasNode("birch-node"), "second workflow did not load");
  action("Send to desktop")!.click();
  await until(() => writes.length === 1 && notices.some(n => n.level === "info") &&
    action("Create Art")?.disabled === false, "desktop action did not finish");
  const desktop = JSON.parse(writes[0].body);
  check(writes[0].path === "/first/v1/hook-bridge/workflows/instantiate" && writes[0].method === "POST" &&
    desktop.mode === "reference" && desktop.workflowId === "birch" && desktop.nodes[0].id === "birch-node", "wrong desktop graph or mode");
  action("Create Art")!.click();
  await until(() => artRequests.length === 1 && !document.querySelector<HTMLSelectElement>(workflow)!.disabled,
    "Art action did not finish");
  check(artRequests[0].workflowId === "birch" && artRequests[0].workflowName === "birch"
    && artRequests[0].tool.id === "otter-wf-birch" && artRequests[0].tool.params?.length === 0,
  "Art inherited the exposed level from A or returned the wrong tool");
  const yaml = JSON.parse(writes[1].body).data;
  check(writes[1].method === "PUT" && writes[1].path === "/first/v1/workflows/birch" &&
    yaml.includes("birch-node") && yaml.includes("birch-value") && !yaml.includes("atlas-"), "wrong saved YAML");

  choose(workflow, LIVE_WORKFLOW_ID);
  await until(() => !!document.querySelector(`${target} option[value="device:remote"]`) &&
    [...polls.values()].some(p => p.ms === 4000), "source discovery did not start");
  choose(target, "device:remote");
  await until(() => calls.remote > 0, "target poll did not start");
  holdSources = true;
  const before = calls.sources;
  tickPoll(4000); tickPoll(4000); tickPoll(1500); tickPoll(1500);
  await tick();
  check(calls.sources === before + 1 && calls.remote === 1, "poll ticks overlapped before the previous reply");
  choose(target, "device:new");
  await until(() => hasNode("new-target-node"), "new live target did not load");
  sources.release(); remote.release(); await tick(); await tick();
  check(hasNode("new-target-node") && !hasNode("late-remote-node"), "late poll replaced the selected target");
  const baseline = { ...calls };
  const domVisibility = (hidden: boolean) => {
    Object.defineProperty(document, "hidden", { configurable: true, value: hidden });
    document.dispatchEvent(new Event("visibilitychange"));
  };
  // The host may restore before the WebView reports visibility, or vice versa.
  setNativeDisplayVisible(false);
  check(!polls.size && hasNode("new-target-node"), "tray hide discarded the snapshot or left display timers active");
  domVisibility(true);
  setNativeDisplayVisible(true);
  check(!polls.size, "native restore ignored hidden document");
  domVisibility(false);
  domVisibility(false);
  await until(() => calls.sources === baseline.sources + 1 && calls.selected === baseline.selected + 1,
    "restore did not refresh the existing source and selected target exactly once");
  check(polls.size === 2, "restore duplicated polling timers");
  domVisibility(true);
  check(!polls.size, "hidden browser tab retained polling timers");
  setNativeDisplayVisible(false);
  domVisibility(false);
  check(!polls.size, "DOM visibility overrode native tray hide");
  setNativeDisplayVisible(true);
  Reflect.deleteProperty(document, "hidden");
  document.getElementById("switch-daemon")!.click();
  await until(() => calls.switchedList > 0, "second daemon list did not start");
  check(!hasNode("new-target-node") && !document.querySelector(`${workflow} option[value="birch"]`),
    "new daemon exposed the previous daemon's live target or workflow list");
  switchedList.release();
  await until(() => document.querySelector(`${workflow} option[value="cedar"]`), "replacement daemon workflow list did not load");
  check(!document.querySelector(`${workflow} option[value="birch"]`), "replacement list retained old workflows");
  root.unmount();
  setNativeDisplayVisible(false); setNativeDisplayVisible(true);
  check(!polls.size, "unmounted polls were rearmed");
  await checkCanvasPan();
  await checkAppPolling();
}

run().then(() => finish("PASS"), e => finish(String(e)));
function finish(body: string) { void network("/result", { method: "POST", body }); }
