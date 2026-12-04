import { createRoot } from "react-dom/client";
import { mockIPC } from "@tauri-apps/api/mocks";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { SettingsAppSwitcher, SettingsNavigationProvider, SettingsSubheaderBar } from "../src/components/settings/SettingsNavigation";
import { SettingsPanel } from "../src/components/settings/SettingsPanel";
import { setLanguage } from "../src/i18n/index";
import { setNativeDisplayVisible } from "../src/services/displayPolling";
import { DEFAULT_LOOM_SETTINGS, type LoomSettings, type LoomSnapshot } from "../src/services/loomApi";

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
const reply = (value: unknown, status = 200) => Response.json(value, { status });
window.fetch = async (input, init) => {
  const url = String(input);
  if (!url.includes("/v1/")) return network(input, init);
  if (url.endsWith("/v1/runtime/app-paths")) { ++paths; return reply({}, 503); }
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
