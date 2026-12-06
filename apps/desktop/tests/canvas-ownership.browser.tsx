import { useState } from "react";
import { createRoot } from "react-dom/client";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { appToastSubscribers, type AppToastEntry } from "../src/components/feedback/AppFeedback";
import { OtterCanvasThumbnail, type WorkflowArtCreationRequest } from "../src/components/otter/OtterCanvasThumbnail";
import { LIVE_WORKFLOW_ID } from "../src/components/otter/otterCanvasThumbnailModel";
import { setLanguage } from "../src/i18n/index";
import { DEFAULT_LIVE_CANVAS_TARGET } from "../src/services/otterCanvas";
import { setNativeDisplayVisible } from "../src/services/displayPolling";
import { artNode, ioSnapshot } from "../src/services/otterCanvas.test-fixtures";
import type { LoomToolDefinition } from "../src/services/loomApi";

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
  if (path.endsWith("?target=device%3Aremote")) {
    calls.remote++; await remote.wait; return Response.json(graph("late-remote-node"));
  }
  if (path.endsWith("?target=device%3Anew")) { calls.selected++; return Response.json(graph("new-target-node")); }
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
}

run().then(() => finish("PASS"), e => finish(String(e)));
function finish(body: string) { void network("/result", { method: "POST", body }); }
