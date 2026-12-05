import { createRoot } from "react-dom/client";
import { mockIPC } from "@tauri-apps/api/mocks";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { appToastSubscribers, type AppToastEntry } from "../src/components/feedback/AppFeedback";
import { SettingsAppSwitcher, SettingsNavigationProvider, SettingsSubheaderBar } from "../src/components/settings/SettingsNavigation";
import { SettingsPanel } from "../src/components/settings/SettingsPanel";
import { setLanguage } from "../src/i18n/index";
import { setNativeDisplayVisible } from "../src/services/displayPolling";
import { DEFAULT_LOOM_SETTINGS, type LoomSettings, type LoomSnapshot } from "../src/services/loomApi";
import type { Policy } from "../src/services/loomApi/shortcutPolicy";

const network = window.fetch.bind(window);
const stored = structuredClone(DEFAULT_LOOM_SETTINGS);
stored.mcp.request_timeout_seconds = 300;
stored.engine.python_interpreter = "custom-python";
stored.shortcuts.capture.keys = "Ctrl+F9";
stored.loom_cache.art_cache_retention_days = 17;
stored.hook_cache.recycle_bin_max_entries = 23;
const writes: Array<{ url: string; settings: LoomSettings }> = [];
let mode: "ok" | "unavailable" | "incomplete" = "ok";
let reads = 0, paths = 0, shortcutReads = 0;
const policyWrites: Array<{ url: string; policy: Policy }> = [];
const toasts: AppToastEntry[] = [];
appToastSubscribers.add((toast) => toasts.push(toast));
let acceptLocaleRequest = false, rejectPolicyRequest = false, localeRequests = 0;
const shortcutDevices = ["a", "b"].map((id) => ({
  id, name: `Otter ${id}`, kind: "computer", address: `otter://${id}`,
  approval: "approved", createdAt: 1,
  locale: { active: true, receiverGeneration: `fixture-${id}`, revision: 1, language: "en",
    supportedLanguages: ["en", "zh-Hans"], reportedAt: 1, request: null },
  shortcuts: {
    protocol: "neuro.otter.shortcuts.v1", active: true, receiverGeneration: `fixture-${id}`,
    revision: 1, policy: { bindings: [], fullscreen: { enabled: true, scope: "games_only" } },
    enabled: true, suppressed: false, registered: Array(6).fill(true), request: null,
  },
}));
const reply = (value: unknown, status = 200) => Response.json(value, { status });
window.fetch = async (input, init) => {
  const url = String(input);
  if (!url.includes("/v1/")) return network(input, init);
  if (url.endsWith("/v1/runtime/app-paths")) { ++paths; return reply({}, 503); }
  if (url === "/c/v1/devices") return reply({ devices: shortcutDevices, pending: [], connectedClients: 2 });
  if (url === "/c/v1/devices/b/locale-requests") {
    ++localeRequests;
    if (!acceptLocaleRequest) return reply({}, 409);
    return reply({ locale: { ...shortcutDevices[1].locale,
      request: { ...JSON.parse(String(init?.body)), status: "pending", validForMs: 15000, expiresAt: 15001 } } }, 202);
  }
  if (url.startsWith("/c/v1/devices/") && url.endsWith("/shortcut-requests")) {
    const body = JSON.parse(String(init?.body));
    policyWrites.push({ url, policy: body.policy });
    return rejectPolicyRequest
      ? reply({ requestId: body.requestId, status: "conflict" })
      : reply({ requestId: body.requestId, status: "pending" }, 202);
  }
  if (url.endsWith("/v1/settings/shortcuts")) { ++shortcutReads; return reply({ shortcuts: Object.values(stored.shortcuts) }); }
  if (url.endsWith("/v1/settings")) {
    if (init?.method === "PUT") {
      const settings = JSON.parse(String(init.body)) as LoomSettings;
      writes.push({ url, settings });
      return reply({ settings, saved: true });
    }
    ++reads;
    if (mode === "unavailable") return reply({}, 503);
    if (mode === "incomplete") return reply({});
    return reply({ settings: stored });
  }
  throw Error(`Unexpected request: ${url}`);
};

const root = createRoot(document.getElementById("root")!);
function render(baseUrl: string, connectionState: LoomSnapshot["connectionState"] = "online") {
  const snapshot: LoomSnapshot = { baseUrl, connectionState, tools: [], capabilities: [], workflows: [],
    pythonArts: [], mcpServers: [], hookBridge: null, error: null, health: null, status: null, checkedAt: "",
    settings: { root: "", tea: "", hook: "", talk: "" } };
  root.render(<LoomUiProvider><SettingsNavigationProvider><SettingsAppSwitcher/><SettingsSubheaderBar/><SettingsPanel snapshot={snapshot}/></SettingsNavigationProvider></LoomUiProvider>);
}
const tray = () => document.querySelector<HTMLInputElement>('[data-setting-id="loom-tray"] input');
const retry = () => document.querySelector<HTMLButtonElement>('[role="alert"] button');
const tab = (name: string) => [...document.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find(t => t.textContent?.trim() === name);
const pause = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
async function until(check: () => boolean, message: string) {
  const end = performance.now() + 4000;
  while (!check()) { if (performance.now() > end) throw Error(message); await pause(16); }
}
function requireThat(ok: boolean, message: string) { if (!ok) throw Error(message); }

async function run() {
  render("/a");
  await until(() => paths > 0 && !!tray()?.matches(":enabled"), "optional path failure blocked valid settings");
  tray()!.click();
  setNativeDisplayVisible(false);
  await until(() => writes.length === 1, "pending tray change did not save while hidden");
  const expected = structuredClone(stored);
  expected.general.minimize_to_tray = !stored.general.minimize_to_tray;
  requireThat(writes[0].url === "/a/v1/settings" && JSON.stringify(writes[0].settings) === JSON.stringify(expected),
    "editing the tray switch overwrote unrelated daemon settings");
  requireThat(shortcutReads === 0, "autosave used a second, non-atomic shortcut snapshot");
  setNativeDisplayVisible(true);
  tab("Cache")!.click();
  await until(() => [...document.querySelectorAll<HTMLSelectElement>("#cache select")].some(s => s.value === "17"),
    "cache UI showed a preset instead of the stored value");
  tab("General")!.click();

  mode = "unavailable";
  render("/b");
  await until(() => !!retry(), "required settings read failed without a retry action");
  requireThat(!tray() || tray()!.matches(":disabled"), "failed load left online edits enabled");
  tray()?.click();
  tab("Network")!.click();
  await until(() => !!document.querySelector('[data-setting-id="loom-connection"]'), "load failure blocked connection recovery");
  tab("General")!.click();
  mode = "incomplete";
  const before = reads;
  retry()!.click();
  await until(() => reads > before && !!retry(), "empty settings envelope unlocked editing");
  await pause(450);
  requireThat(writes.length === 1, "failed hydration wrote defaults to the new daemon");

  stored.shortcuts = {};
  mode = "ok";
  retry()!.click();
  await until(() => !retry() && !!tray()?.matches(":enabled"), "explicit retry did not recover");
  tray()!.click();
  await until(() => writes.length === 2, "recovered settings did not save");
  requireThat(writes[1].url === "/b/v1/settings" && Object.keys(writes[1].settings.shortcuts).length === 0,
    "recovery saved to the wrong daemon or invented shortcuts");
  render("/b", "offline");
  await until(() => !!tray()?.checked && tray()!.matches(":enabled"), "offline editing did not reset to local defaults");
  tray()!.click();
  await pause(450);
  requireThat(!tray()?.checked && writes.length === 2, "offline change was persisted remotely");

  stored.shortcuts = { ...DEFAULT_LOOM_SETTINGS.shortcuts, capture: { ...DEFAULT_LOOM_SETTINGS.shortcuts.capture, keys: "Ctrl+F9" } };
  render("/c");
  await until(() => !!tray()?.matches(":enabled"), "shortcut test could not load settings");
  tab("Otter")!.click();
  const targets = () => document.querySelector<HTMLSelectElement>(".settings-otter-target-select");
  await until(() => targets()?.options.length === 3, "shortcut device list did not load");
  tab("Shortcuts")!.click();
  targets()!.value = "b";
  targets()!.dispatchEvent(new Event("change", { bubbles: true }));
  await pause(250);
  requireThat(policyWrites.length === 0, "opening or retargeting Settings submitted a saved shortcut to Otter");
  const editCapture = () => document.querySelector<HTMLButtonElement>(".otter-shortcut-cell button");
  await until(() => !!editCapture(), "capture shortcut editor did not appear");
  editCapture()!.click();
  const capture = () => document.querySelector<HTMLButtonElement>('[role="dialog"] .shortcut-capture-field');
  await until(() => !!capture(), "shortcut editor did not open");
  capture()!.dispatchEvent(new KeyboardEvent("keydown", { key: "F8", ctrlKey: true, bubbles: true, cancelable: true }));
  const apply = () => document.querySelector<HTMLButtonElement>('[role="dialog"] .shortcut-edit-dialog__footer button:last-child');
  await until(() => !!apply()?.matches(":enabled"), "valid shortcut could not be applied");
  apply()!.click();
  await until(() => policyWrites.length > 0, "explicit shortcut edit did not reach Otter");
  await pause(300);
  const submitted = policyWrites[0];
  requireThat(policyWrites.length === 1 && submitted.url === "/c/v1/devices/b/shortcut-requests"
    && submitted.policy.bindings.some(({ action, chord }) => action === "capture.region" && chord?.key === 119 && chord.modifiers === 2),
    "explicit shortcut edit did not submit exactly one request to the selected device");
  tab("General")!.click();
  const displayLanguage = () => document.querySelector<HTMLSelectElement>('[data-setting-id="otter-language"] select');
  await until(() => !!displayLanguage()?.matches(":enabled"), "Otter language selector did not load");
  toasts.length = 0;
  const requestLanguage = () => {
    displayLanguage()!.value = "zh-Hans";
    displayLanguage()!.dispatchEvent(new Event("change", { bubbles: true }));
  };
  requestLanguage();
  await until(() => toasts.length > 0, "rejected language change had no feedback");
  requireThat(localeRequests === 1 && toasts[0].level === "warning" && displayLanguage()?.value === "en",
    "rejected language change appeared to be applied");
  acceptLocaleRequest = true;
  toasts.length = 0;
  requestLanguage();
  await until(() => toasts.length > 0, "queued language change had no feedback");
  requireThat(localeRequests === 2 && toasts[0].level === "info" && !toasts[0].text.includes("Applied")
    && displayLanguage()?.value === "en", "queued language change appeared to be applied");
  rejectPolicyRequest = true;
  toasts.length = 0;
  const dnd = document.querySelector<HTMLSelectElement>('[data-setting-id="otter-dnd"] select')!;
  dnd.value = "off";
  dnd.dispatchEvent(new Event("change", { bubbles: true }));
  await until(() => toasts.length > 0, "conflicting fullscreen policy had no feedback");
  requireThat(policyWrites.length === 2 && toasts[0].level === "warning" && dnd.value === "games",
    "conflicting fullscreen policy appeared to be applied");
  targets()!.value = "all";
  targets()!.dispatchEvent(new Event("change", { bubbles: true }));
  tab("Loom")!.click();
  tab("General")!.click();
  render("/b", "offline");
  await until(() => !!tray()?.matches(":enabled"), "settings did not reset after the shortcut fixture");

  // The watermark form is desktop-only and only renders after a successful native read.
  mockIPC(command => {
    if (command !== "read_otter_watermark") throw Error(`Unexpected IPC: ${command}`);
    return {
      revision: null,
      mark: { enabled: false, pattern: "Otter", position: 4, angle: -30, step: [240, 144], size: 32, rgb: 0xffffff, opacity: 65 },
    };
  });
  Reflect.set(globalThis, "isTauri", true);
  tab("Otter")!.click();
  const watermark = () => document.querySelector<HTMLElement>('[data-setting-id="otter-watermark"]');
  await until(() => !!watermark()?.querySelector('input[type="color"]'), "Otter desktop watermark form did not render");
  const expectedTokens = ["{date}", "{time}", "{timestamp}", "{width}", "{height}", "{sourceApp}"].join(" ");
  const hint = () => watermark()?.querySelector("small")?.textContent ?? "";
  const tokens = () => (hint().match(/\{[^}]+\}/g) ?? []).join(" ");
  requireThat(tokens() === expectedTokens, "English watermark help lost its literal variables");
  const englishHint = hint();
  setLanguage("zh-Hans");
  await until(() => !!hint() && hint() !== englishHint, "Chinese watermark help did not render");
  requireThat(tokens() === expectedTokens, "Chinese watermark help lost its literal variables");
  tab("Loom")!.click();
  await until(() => !!tray()?.getClientRects().length, "Loom settings did not recover after visiting Otter");
}
window.addEventListener("error", event => finish(String(event.error ?? event.message)));
run().then(() => finish("PASS"), e => finish(String(e)));
function finish(result: string) { void network("/result", { method: "POST", body: result }); }
