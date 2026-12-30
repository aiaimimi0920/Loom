// Exercise the real React controls and transport with a disposable, synthetic Tauri peer.
import { createRoot } from "react-dom/client";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { OrchComputePanel } from "../src/components/settings/orch/OrchComputePanel";
import { setLanguage } from "../src/i18n/index.ts";
import { setNativeDisplayVisible } from "../src/services/displayPolling";
import "../src/styles.css";
import "@neuro/ui/styles.css";

const network = window.fetch.bind(window);
const base = "http://127.0.0.1:18765";
const origin = "https://orch.example.org";
const unregistered = { status: "unregistered", signedIn: true, canExecute: false };
const connected = {
  status: "connected", signedIn: true, canExecute: true, wsConnected: true, audience: origin,
  loomId: `loom-${"a".repeat(64)}`, workspace: "b".repeat(64), bindingVersion: 4, enrollmentGeneration: 8,
  nodeToken: "SECRET", label: "SECRET",
};
const disabled = { status: "disabled", localPlatform: "windows-x86_64", packageConfigured: true };
const running = { ...disabled, status: "connected", version: "1.0.5", canUpdate: true, herdr: true };
let control: object = { status: "signed_out", signedIn: false, canExecute: false };
let compute: object = { status: "disabled" };
let otter: object = { devices: [], packageConfigured: true };
let nextOtter: object, otterAck: object;
let remote = true, reads = 0, failPost = false, webRequests = 0;
const writes: { action: string; body: unknown }[] = [];
let holdRead = false;
let resume: (() => void) | undefined;

function check(ok: unknown, message: string) { if (!ok) throw new Error(message); }
window.fetch = async () => { ++webRequests; throw new Error("Unexpected web request"); };

async function invoke(command: string, args: { baseUrl: string; path: string; body: unknown }) {
  if (command === "get_loom_connection_profile") return { mode: remote ? "remote" : "local", activeUrl: base };
  check(!remote && args.baseUrl === base && args.path.startsWith("/v1/orch-uplink/"), "cross-target request");
  const action = args.path.split("/").at(-1)!;
  if (command === "get_loom_daemon_json") {
    ++reads;
    if (holdRead) await new Promise<void>(resolve => { resume = resolve; });
    if (action === "status") return control;
    if (action === "otter-compute") return otter;
    check(action === "compute-status", "unexpected read");
    return compute;
  }
  check(command === "post_loom_daemon_json", "unexpected command");
  writes.push({ action, body: args.body });
  if (failPost) throw new Error("SECRET");
  switch (action) {
    case "connect": return control = connected;
    case "otter-compute": otter = nextOtter; return otterAck;
    case "compute-enable": return compute = { ...disabled, status: "preparing" };
    case "compute-update": compute = { ...running, updateStatus: "checking" }; return { status: "checking" };
    case "compute-disable": return compute = disabled;
    case "disconnect": return control = unregistered;
    default: throw new Error("unexpected write");
  }
}

const card = () => document.querySelector<HTMLElement>('[data-setting-id="loom-orch"]');
const has = (text: string) => card()?.textContent?.includes(text) === true;
const button = (text: string, dialog = false) => [...document.querySelectorAll<HTMLButtonElement>(
  dialog ? '[role="alertdialog"] button' : '[data-setting-id="loom-orch"] button',
)].find(item => item.textContent?.trim() === text);
const inputs = () => [...card()!.querySelectorAll("input")];
const delay = () => new Promise(resolve => setTimeout(resolve, 20));
async function until(checkNow: () => boolean, reason: string) {
  const deadline = performance.now() + 4000;
  while (!checkNow()) { check(performance.now() < deadline, reason); await delay(); }
}
async function click(text: string, dialog = false) {
  await until(() => button(text, dialog)?.disabled === false, `missing active button: ${text}`);
  button(text, dialog)!.click();
  await delay();
}
async function input(index: number, value: string) {
  const element = inputs()[index];
  check(element && !element.disabled, `missing input: ${index}`);
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(element, value);
  element.dispatchEvent(new Event("input", { bubbles: true }));
  await delay();
}
function layout(width: number) {
  const panel = card()!;
  panel.closest<HTMLElement>(".settings-workspace")!.style.width = `${width}px`;
  check(panel.scrollWidth <= panel.clientWidth + 1 && panel.getBoundingClientRect().width <= width, `overflow at ${width}`);
  for (const list of panel.querySelectorAll<HTMLElement>(".settings-orch__devices")) {
    check(list.scrollWidth <= list.clientWidth + 1, `Otter list overflow at ${width}`);
  }
}

async function exerciseOtter() {
  const fleet = (devices: object[], packageConfigured = true) => ({ devices, packageConfigured, url: "SECRET" });
  const devices = ["device-a", "device-b"].map(hostId => ({
    hostId, name: "Office", online: true, enabled: false, herdr: false, version: null, status: "disabled", code: null,
    token: "SECRET",
  }));
  const other = { ...devices[0], hostId: "device-c", name: "Workstation".repeat(10), enabled: true, status: "offline", online: false };
  const boxes = () => inputs().filter(el => el.type === "checkbox");
  const dialog = () => document.querySelector('[role="alertdialog"]');
  await until(() => has("Otter compute status unavailable"), "missing service presented as no devices");
  check(inputs().length === 2, "local executor config blocked by missing Otter API");
  otter = fleet([...devices, other]);
  await click("Refresh");
  await until(() => boxes().length === 3, "Otter inventory did not appear");
  layout(300); layout(720);
  check(!has("SECRET") && has("Executor offline") && !has("Executor online"), "device presence mistaken for compute");
  boxes()[1].focus();
  check(boxes()[1] === document.activeElement, "device selection not focusable");
  boxes()[1].click();
  await until(() => has("1 selected"), "single selection failed");
  await click("Select all");
  check(has("3 selected") && !button("Disable (1)")?.disabled, "mixed selection actions missing");
  await click("Enable (2)");
  await until(() => !!dialog(), "missing Otter authorization");
  check(dialog()?.textContent?.includes("device-a") && dialog()?.textContent?.includes("device-b")
    && !dialog()?.textContent?.includes("device-c") && dialog()?.textContent?.split(/\s+/u).some(word => word === origin), "approval scope mixed up");
  document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  await until(() => !dialog(), "Escape did not dismiss Otter authorization");
  check(writes.length === 6, "Escape caused a grant");
  await click("Enable (2)");
  otter = fleet([{ ...devices[0], name: "Replaced" }, devices[1], other]);
  await click("Enable (2)", true);
  await until(() => has("target or its state changed"), "renamed Otter target was not rejected");
  check(writes.length === 6 && !boxes().length, "stale Otter approval survived");
  otter = fleet([...devices, other]);
  await click("Refresh");
  await click("Select all");
  await click("Enable (2)");
  const ready = devices.map(d => ({ ...d, enabled: true, status: "connected", version: "1.0.5", herdr: true }));
  otterAck = fleet([...ready, other]);
  nextOtter = fleet([{ ...ready[0], status: "awaiting_consent", herdr: false, version: null },
    { ...ready[1], status: "installing", herdr: false }, other]);
  await click("Enable (2)", true);
  await until(() => has("Awaiting approval in Otter") && has("Installing"), "Otter grant or install readback missing");
  check(!has("Executor online") && !has("SECRET") && has("0 selected"), "grant implies capacity or stale selection");
  otter = fleet([...ready, other]);
  await until(() => has("Executor online") && has("1.0.5") && has("Herdr"), "Otter polling did not converge");
  await click("Select all");
  nextOtter = fleet([{ ...ready[0], status: "updating" }, { ...ready[1], status: "busy" }, other]);
  await click("Check and update (2)");
  await until(() => has("Updating") && has("Busy"), "Otter upgrade progress missing");
  check(!button("Check and update (2)"), "duplicate update active");
  otter = fleet([{ ...ready[0], status: "restored", code: "orch_package_signature_invalid" }, ready[1], other], false);
  await click("Refresh");
  check(has("Previous version restored") && has("failed integrity") && has("0 selected"), "rollback status or approval reset missing");
  await click("Select all");
  check(button("Check and update (0)")?.disabled, "upgrade allowed without a signed source");
  await click("Disable (3)");
  nextOtter = otterAck = fleet([...devices, { ...other, enabled: false, status: "disabled" }], false);
  await click("Disable (3)", true);
  await until(() => boxes().length === 3 && boxes().every(el => el.disabled && !el.checked), "offline revocation did not apply");
  const ids = devices.map(d => d.hostId);
  check(JSON.stringify(writes.slice(6)) === JSON.stringify(["enable", "update", "disable"].map(action => ({
    action: "otter-compute", body: { action, deviceIds: action === "disable" ? [...ids, other.hostId] : ids },
  }))), "Otter requests leaked credentials, configuration, or unrelated targets");
  otter = fleet(devices);
  await click("Refresh");
  await click("Select all");
  await click("Enable (2)");
  nextOtter = fleet(devices); otterAck = fleet(ready);
  await click("Enable (2)", true);
  await until(() => has("Result unconfirmed"), "inconsistent Otter readback presented as accepted");
  await click("Refresh");
  setLanguage("zh-Hans");
  await until(() => has("Otter 设备计算") && has("启用计算（0）"), "Otter labels missing");
  layout(300);
  check(writes.length === 10 && !webRequests && !has("SECRET"), "Otter write replayed or sent through Web");
}

async function run() {
  const root = createRoot(document.getElementById("root")!);
  const show = (online = true, baseUrl = base) => root.render(<LoomUiProvider>
    <div className="settings-workspace"><div className="settings-workspace__content">
      <OrchComputePanel baseUrl={baseUrl} online={online} />
    </div></div>
  </LoomUiProvider>);
  show();
  await until(() => has("Local desktop only"), "Web was not blocked");
  Reflect.set(window, "isTauri", true);
  Reflect.set(window, "__TAURI_INTERNALS__", { invoke });
  show(false);
  await until(() => has("Offline"), "offline controls remained");
  show();
  await until(() => has("Local desktop only"), "remote loopback was not blocked");
  check(!reads && !webRequests && !writes.length, "untrusted session made a request");
  remote = false;
  show(false);
  await until(() => has("Offline"), "offline state did not reset");
  show();
  await until(() => has("Sign in to NAccount"), "signed out state missing");
  check(reads === 1 && !inputs().length, "signed out session read compute status or exposed inputs");
  control = unregistered;
  await click("Refresh");
  await until(() => inputs().length === 1, "registration not offered");
  await input(0, `${origin}/v1?token=SECRET`);
  check(button("Connect to Orch")?.disabled, "non-origin URL accepted");
  await input(0, `${origin}/`);
  await click("Connect to Orch");
  await until(() => has("Update the local Loom service"), "legacy package readiness assumed");
  check(writes.length === 1 && !inputs().length && !has("SECRET"), "registration leaked credentials or started compute");
  compute = { ...disabled, packageConfigured: false };
  await click("Refresh");
  await until(() => has("Configure the signed package source"), "unconfigured source was accepted");
  compute = disabled;
  await click("Refresh");
  await until(() => inputs().length === 2, "project and Herdr controls missing");
  layout(300); layout(720);
  await input(0, "C:/Approved");
  await input(1, "C:/Approved/herdr.toml");
  check(button("Enable local compute")?.disabled, "project-owned config accepted");
  await input(1, "C:/Local/herdr.toml");
  await click("Enable local compute");
  control = { ...connected, enrollmentGeneration: 9 };
  await click("Enable local compute", true);
  await until(() => has("target or its state changed"), "stale authorization not discarded");
  check(writes.length === 1 && !inputs().length, "replayed stale grant");
  await click("Refresh");
  await until(() => inputs().length === 2, "could not refresh after registration change");
  check(inputs().every(item => !item.value), "old project grant survived re-enrollment");
  await input(0, "C:/Approved");
  await input(1, "C:/Local/herdr.toml");
  await click("Enable local compute");
  await click("Enable local compute", true);
  await until(() => has("Preparing executor"), "acknowledgement was not followed by a read");
  check(!button("Enable local compute") && !button("Check and update"), "preparing executor accepted a second start");
  compute = running;
  await until(() => has("Executor online") && has("1.0.5"), "asynchronous executor status never reconciled");
  await click("Check and update");
  await until(() => has("Checking for updates"), "upgrade phase missing");
  check(!button("Check and update"), "upgrade was offered twice");
  compute = { ...running, updateStatus: "restored", updateError: "SECRET" };
  await click("Refresh");
  await until(() => has("Previous version restored"), "rollback not visible");
  check(!has("SECRET"), "raw update error leaked");
  await click("Disable compute");
  await click("Cancel", true);
  check(writes.length === 3, "cancel stopped the executor");
  await click("Disable compute");
  await click("Disable compute", true);
  await until(() => has("Executor disabled"), "disable not applied");
  await click("Disconnect");
  await click("Disconnect", true);
  await until(() => has("Not registered"), "disconnect not applied");
  check(JSON.stringify(writes) === JSON.stringify([
    { action: "connect", body: { audience: origin } },
    { action: "compute-enable", body: { projectsRoot: "C:/Approved", herdrConfig: "C:/Local/herdr.toml" } },
    ...["compute-update", "compute-disable", "disconnect"].map(action => ({ action, body: {} })),
  ]), "commands or fields differed from the daemon contract");

  failPost = true;
  await input(0, origin);
  await click("Connect to Orch");
  await until(() => has("Result unconfirmed"), "unconfirmed write was presented as successful");
  check(!has("SECRET") && !inputs().length, "unsafe error or stale inputs");
  setNativeDisplayVisible(false); setNativeDisplayVisible(true);
  failPost = false;
  await click("Refresh");
  await until(() => inputs().length === 1, "explicit refresh failed");
  await input(0, origin);
  holdRead = true;
  await click("Connect to Orch");
  await until(() => !!resume, "missing final preflight");
  show(true, "http://remote.example.org:18765");
  await until(() => has("Local desktop only"), "switch left an active form");
  holdRead = false; resume!();
  setLanguage("zh-Hans");
  await until(() => has("Orch 本机计算") && has("仅限本机桌面端"), "localized view missing");
  layout(300);
  check(writes.length === 6 && webRequests === 0, "replayed a command after failure or target switch");
  setLanguage("en");
  control = connected; compute = disabled; otter = {};
  show();
  await exerciseOtter();
  root.unmount();
}

void run().then(
  () => network("/result", { method: "POST", body: "PASS" }),
  (error: unknown) => network("/result", { method: "POST", body: String(error).slice(0, 800) }),
);
