import { createRoot } from "react-dom/client";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { appToastSubscribers, type AppToastEntry } from "../src/components/feedback/AppFeedback";
import { SettingsAppSwitcher, SettingsNavigationProvider, SettingsSearch, SettingsSubheaderBar } from "../src/components/settings/SettingsNavigation";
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
const pinReads: string[] = [];
type DeviceRequest = { requestId: string; receiverGeneration: string; expectedRevision: number };
const policyWrites: Array<DeviceRequest & { url: string; policy: Policy }> = [];
const toasts: AppToastEntry[] = [];
appToastSubscribers.add((toast) => toasts.push(toast));
let acceptLocaleRequest = false, rejectPolicyRequest = false;
const localeRequests: Array<DeviceRequest & { language: string }> = [];
const shortcutDevices = ["a", "b"].map((id) => ({
  id, name: "Same Otter", kind: "computer", address: id === "a" ? "otter://local" : "otter://connection",
  approval: "approved", enabled: true, publicKey: `fixture-key-${id}`, createdAt: 1,
  locale: { active: true, receiverGeneration: `fixture-${id}`, revision: 1, language: "en",
    supportedLanguages: ["en", "zh-Hans"], reportedAt: 1, request: null },
  shortcuts: {
    protocol: "neuro.otter.shortcuts.v1", active: true, receiverGeneration: `fixture-${id}`,
    revision: 1, policy: { bindings: [], fullscreen: { enabled: true, scope: "games_only" } },
    enabled: true, suppressed: false, registered: Array(6).fill(true), request: null,
  },
}));
const protocol = "neuro.otter.watermark.v1";
const defaultMark = { enabled: false, pattern: "Otter", position: 4, angle: -30, step: [240, 144], size: 32, rgb: 0xffffff, opacity: 65 };
type DeviceId = "a" | "b";
type Request = { requestId: string; expectedRevision: string; receiverGeneration: string; mark: typeof defaultMark };
const watermarkState = {
  a: { snapshot: { mark: { ...defaultMark, pattern: "Device A", enabled: true }, revision: "a".repeat(64) }, offline: false },
  b: { snapshot: { mark: { ...defaultMark, pattern: "Device B" }, revision: "b".repeat(64) }, offline: false },
};
const watermarkWrites: { id: DeviceId; request: Request }[] = [];
const lastRequest: Partial<Record<DeviceId, Request>> = {};
const receipts: Partial<Record<DeviceId, { requestId: string; status: string; appliedRevision?: string }>> = {};
let releaseA: (() => void) | undefined;
let releaseB: (() => void) | undefined;
let deferA = false, deferB = false, hideDeviceB = false, includeIneligible = false, unreadableB = false;
let localAliasWatermarkReads = 0;
const appliedResponses = new Set<string>();

function settleWatermark(id: DeviceId, status: "applied" | "conflict") {
  const request = lastRequest[id]!;
  const appliedRevision = status === "applied" ? watermarkWrites.length.toString(16).padStart(63, "0") + id : undefined;
  if (appliedRevision) watermarkState[id].snapshot = { mark: request.mark, revision: appliedRevision };
  receipts[id] = { requestId: request.requestId, status, appliedRevision };
}

async function watermarkResponse(id: DeviceId, init?: RequestInit) {
  const identity = { protocol, deviceId: id, receiverGeneration: `fixture-${id}` };
  const state = watermarkState[id];
  if (init?.method === "POST") {
    requireThat(!state.offline, "watermark was submitted to an offline device");
    const request = JSON.parse(String(init.body)) as Request;
    requireThat(request.expectedRevision === state.snapshot.revision &&
      request.receiverGeneration === identity.receiverGeneration, "stale or foreign revision used");
    watermarkWrites.push({ id, request });
    lastRequest[id] = request;
    const receipt = { requestId: request.requestId, status: "pending" };
    receipts[id] = receipt;
    return reply({ ...identity, receipt }, 202);
  }
  const snapshot = state.snapshot;
  if (id === "a" && deferA) {
    deferA = false;
    await new Promise<void>((resolve) => { releaseA = resolve; });
  }
  if (id === "b" && receipts.b?.status === "pending" && deferB) {
    deferB = false;
    await new Promise<void>((resolve) => { releaseB = resolve; });
  }
  if (state.offline) return reply({ ...identity, state: "offline" });
  if (id === "b" && unreadableB) return reply({ ...identity, state: "unavailable", snapshot: null });
  const receipt = receipts[id];
  if (receipt?.status === "applied") appliedResponses.add(receipt.requestId);
  return reply({
    ...identity, state: "ready", snapshot: receipt?.status === "applied" ? state.snapshot : snapshot,
    receipts: receipt ? [receipt] : [],
  });
}
const reply = (value: unknown, status = 200) => Response.json(value, { status });
window.fetch = async (input, init) => {
  const url = String(input);
  if (!url.includes("/v1/")) return network(input, init);
  if (url.endsWith("/v1/runtime/app-paths")) { ++paths; return reply({}, 503); }
  if (url === "/c/v1/devices") {
    const devices: ((typeof shortcutDevices)[number] & { isLocal?: boolean })[] =
      shortcutDevices.filter(({ id }) => !hideDeviceB || id !== "b");
    if (includeIneligible) {
      devices.push({ ...shortcutDevices[0], id: "device-000-local", publicKey: "", isLocal: true });
      devices.push({ ...shortcutDevices[0], id: "disabled", enabled: false });
      devices.push({ ...shortcutDevices[0], id: "unpaired", publicKey: "" });
    }
    return reply({ devices, pending: [{ ...shortcutDevices[0], id: "pending", approval: "pending" }], connectedClients: 2 });
  }
  const method = init?.method ?? "GET";
  if (url === "/c/api/v1/otter/devices/b/pin-interaction" && method === "GET") {
    pinReads.push(url);
    return reply({ online: true, receiverGeneration: "2".repeat(32), revision: 1,
      policy: { doubleClickAction: "minify", forceRedaction: true }, supportedDoubleClickActions: ["minify"],
      pendingRequestId: null, lastReceipt: null });
  }
  const watermarkPath = url.match(/^\/c\/v1\/devices\/([ab])\/watermark(-requests)?$/);
  if (watermarkPath && method === (watermarkPath[2] ? "POST" : "GET")) {
    return watermarkResponse(watermarkPath[1] as DeviceId, init);
  }
  if (url === "/c/v1/devices/device-000-local/watermark") {
    ++localAliasWatermarkReads;
    return reply({ error: { code: "watermark_device_unavailable", message: "watermark_device_unavailable" } }, 403);
  }
  if (url === "/c/v1/devices/b/locale-requests" && method === "POST") {
    const body = JSON.parse(String(init?.body));
    localeRequests.push(body);
    if (!acceptLocaleRequest) return reply({}, 409);
    return reply({ locale: { ...shortcutDevices[1].locale,
      request: { ...body, status: "pending", validForMs: 15000, expiresAt: 15001 } } }, 202);
  }
  if (url === "/c/v1/devices/b/shortcut-requests" && method === "POST") {
    const body = JSON.parse(String(init?.body));
    policyWrites.push({ ...body, url });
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
  root.render(<LoomUiProvider><SettingsNavigationProvider><SettingsAppSwitcher/><SettingsSearch/><SettingsSubheaderBar/><SettingsPanel snapshot={snapshot}/></SettingsNavigationProvider></LoomUiProvider>);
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
const forDeviceB = (request: DeviceRequest) => typeof request.requestId === "string" && request.requestId.length > 0
  && request.receiverGeneration === "fixture-b" && request.expectedRevision === 1;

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
  includeIneligible = true;
  requireThat(!tab("Interactions"), "Otter interactions unexpectedly appeared in Loom’s own categories");
  tab("Otter")!.click();
  const targets = () => document.querySelector<HTMLSelectElement>(".settings-otter-target-select");
  await until(() => !!targets()?.querySelector('option[value="b"]'), "shortcut device list did not load");
  requireThat([...targets()!.options].map(({ value }) => value).join(",") === "all,a,b",
    "Otter settings must keep exact paired IDs, not the synthetic Loom Host or unpaired records");
  targets()!.value = "b";
  targets()!.dispatchEvent(new Event("change", { bubbles: true }));
  const pin = () => document.querySelector('[data-setting-id="otter-pin-interaction"]');
  await until(() => targets()?.value === "b", "Otter target did not change");
  requireThat(!pin() && pinReads.length === 0, "Otter General mounted or polled pin interactions");
  tab("Shortcuts")!.click();
  await until(() => !!document.querySelector('[data-setting-id="otter-shortcuts"]'), "Shortcuts did not open");
  requireThat(!pin() && pinReads.length === 0, "Shortcuts mounted or polled the separate pin interactions");
  const search = document.querySelector<HTMLInputElement>(".loom-settings-search input")!;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(search, "double-click");
  search.dispatchEvent(new Event("input", { bubbles: true }));
  const result = () => [...document.querySelectorAll<HTMLElement>('[role="option"]')]
    .find(option => option.textContent?.includes("Double-click a pin"));
  await until(() => !!result(), "pin double-click was not indexed for Settings search");
  requireThat(result()!.textContent!.includes("Interactions"), "Settings search put pin double-click in the wrong category");
  result()!.click();
  await until(() => tab("Interactions")?.getAttribute("aria-selected") === "true"
    && pin() === document.activeElement && !!pin()?.querySelector("select:enabled"),
  "Settings search did not open and focus the selected Otter device’s interaction row");
  requireThat(pinReads.length > 0 && !document.querySelector('[data-setting-id="otter-shortcuts"]'),
    "Interactions failed to load the selected policy separately from Shortcuts");
  requireThat(!!pin()?.querySelector('option[value="minify"]:enabled') && !!pin()?.querySelector('option[value="close"]:disabled'),
    "interaction selector did not reflect the selected receiver’s capabilities");
  requireThat(!!document.querySelector('[data-setting-id="otter-force-redaction"] input:checked:enabled'),
    "interaction page did not show the selected device’s redaction policy");
  tab("Shortcuts")!.click();
  await pause(250);
  requireThat(!pin(), "pin interactions remained mounted after switching to Shortcuts");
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
  requireThat(policyWrites.length === 1 && forDeviceB(submitted)
    && submitted.policy.bindings.some(({ action, chord }) => action === "capture.region" && chord?.key === 119 && chord.modifiers === 2),
    "explicit shortcut edit did not submit exactly one request to the selected device");
  const freeze = [...document.querySelectorAll<HTMLElement>(".otter-shortcut-cell")]
    .find(cell => cell.textContent?.includes("Freeze screen and select region"))?.querySelector("button");
  requireThat(!!freeze && !!freeze.textContent?.includes("Shift"), "freeze shortcut was not editable");
  freeze!.click();
  await until(() => !!capture(), "freeze shortcut editor did not open");
  capture()!.dispatchEvent(new KeyboardEvent("keydown", {
    key: "F7", ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true,
  }));
  await until(() => !!apply()?.matches(":enabled"), "valid freeze shortcut could not be applied");
  apply()!.click();
  await until(() => policyWrites.length > 1, "freeze binding did not reach Otter");
  const frozen = policyWrites[1];
  requireThat(policyWrites.length === 2 && forDeviceB(frozen) && frozen.requestId !== submitted.requestId
    && frozen.policy.bindings.some(({ action, chord }) => action === "capture.freeze" && chord?.key === 118 && chord.modifiers === 6),
    "freeze edit did not submit exactly one independent binding to the selected device");
  tab("General")!.click();
  const displayLanguage = () => document.querySelector<HTMLSelectElement>('[data-setting-id="otter-language"] select');
  await until(() => !!displayLanguage()?.matches(":enabled"), "Otter language selector did not load");
  requireThat(!pin(), "pin interactions appeared in General after visiting Interactions");
  toasts.length = 0;
  const requestLanguage = () => {
    displayLanguage()!.value = "zh-Hans";
    displayLanguage()!.dispatchEvent(new Event("change", { bubbles: true }));
  };
  requestLanguage();
  await until(() => toasts.length > 0, "rejected language change had no feedback");
  requireThat(localeRequests.length === 1 && forDeviceB(localeRequests[0]) && localeRequests[0].language === "zh-Hans"
    && toasts[0].level === "warning" && displayLanguage()?.value === "en",
    "rejected language change appeared to be applied");
  acceptLocaleRequest = true;
  toasts.length = 0;
  requestLanguage();
  await until(() => toasts.length > 0, "queued language change had no feedback");
  requireThat(localeRequests.length === 2 && forDeviceB(localeRequests[1]) && localeRequests[1].language === "zh-Hans"
    && localeRequests[1].requestId !== localeRequests[0].requestId
    && toasts[0].level === "info" && !toasts[0].text.includes("Applied")
    && displayLanguage()?.value === "en", "queued language change appeared to be applied");
  rejectPolicyRequest = true;
  toasts.length = 0;
  const dnd = document.querySelector<HTMLSelectElement>('[data-setting-id="otter-dnd"] select')!;
  dnd.value = "off";
  dnd.dispatchEvent(new Event("change", { bubbles: true }));
  await until(() => toasts.length > 0, "conflicting fullscreen policy had no feedback");
  requireThat(policyWrites.length === 3 && forDeviceB(policyWrites[2])
    && policyWrites[2].requestId !== submitted.requestId && policyWrites[2].requestId !== frozen.requestId
    && policyWrites[2].policy.fullscreen.enabled === false
    && policyWrites[2].policy.fullscreen.scope === "games_only" && toasts[0].level === "warning" && dnd.value === "games",
    "conflicting fullscreen policy appeared to be applied");
  const selectTarget = (id: string) => {
    targets()!.value = id;
    targets()!.dispatchEvent(new Event("change", { bubbles: true }));
  };
  const watermark = () => document.querySelector<HTMLElement>('[data-setting-id="otter-watermark"]');
  const watermarkSwitch = () => watermark()?.querySelector<HTMLInputElement>('input[type="checkbox"]');
  const save = () => watermark()?.querySelector<HTMLButtonElement>('button[type="submit"]');
  const reload = () => watermark()?.querySelector<HTMLButtonElement>('button[type="button"]');
  const alert = () => watermark()?.querySelector('[role="alert"]')?.textContent ?? "";
  const pattern = () => watermark()?.querySelector<HTMLInputElement>('.settings-watermark__pattern-input');
  const editPattern = async (value: string) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(pattern()!, value);
    pattern()!.dispatchEvent(new Event("input", { bubbles: true }));
    await until(() => !!save()?.matches(":enabled"), "edited watermark did not become savable");
  };
  requireThat(targets()?.options[1].text !== targets()?.options[2].text, "same-name devices lack ID disambiguation");
  selectTarget("a");
  await until(() => pattern()?.value === "Device A", "the paired local Otter did not load by its registered ID");
  unreadableB = true;
  selectTarget("b");
  await until(() => alert().includes("is connected but could not read"), "an unreadable receiver profile was reported as unpaired");
  requireThat(!watermarkSwitch()?.matches(":enabled"), "unreadable receiver profile exposed an editable default");
  unreadableB = false;
  deferA = true;
  selectTarget("a");
  await until(() => !!releaseA, "first target did not load");
  selectTarget("b");
  await until(() => !!watermarkSwitch()?.matches(":enabled"), "second target did not load");
  releaseA!();
  await pause(40);
  requireThat(!watermarkSwitch()?.checked && pattern()?.value === "Device B", "late A load overwrote B");
  watermarkSwitch()!.click();
  await until(() => !!save()?.matches(":enabled"), "watermark save did not appear");
  deferB = true;
  toasts.length = 0;
  save()!.click();
  await until(() => !!releaseB, "watermark did not wait for an applied receipt");
  requireThat(watermarkWrites.length === 1 && watermarkWrites[0].id === "b" && toasts.length === 0,
    "single-device save sent a broadcast or treated pending as applied");
  selectTarget("a");
  await until(() => !!watermarkSwitch()?.matches(":enabled"), "switch back did not load its own snapshot");
  settleWatermark("b", "applied");
  releaseB!();
  await pause(100);
  requireThat(pattern()?.value === "Device A" && toasts.length === 0, "old applied receipt escaped its target");

  selectTarget("all");
  await until(() => !!watermarkSwitch()?.matches(":enabled"), "broadcast form did not load paired settings");
  requireThat(watermark()?.textContent?.includes("Broadcast the export watermark") === true
    && save()?.textContent === "Save and broadcast" && watermarkWrites.length === 1,
  "All still uses a local editor, cannot unify mixed settings, or wrote during load");
  await editPattern("Shared export");
  save()!.click();
  await until(() => watermarkWrites.length >= 3, "broadcast did not submit to both devices");
  const [a, b] = watermarkWrites.slice(1).sort((left, right) => left.id.localeCompare(right.id));
  requireThat(watermarkWrites.length === 3 && a.id === "a" && b.id === "b"
    && a.request.requestId !== b.request.requestId && a.request.expectedRevision !== b.request.expectedRevision
    && JSON.stringify(a.request.mark) === JSON.stringify(b.request.mark) && b.request.mark.pattern === "Shared export",
  "broadcast did not use independent device CAS and one common watermark");
  settleWatermark("a", "applied");
  await until(() => appliedResponses.has(a.request.requestId), "first broadcast receipt was never read");
  await new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
  requireThat(toasts.length === 0 && !!save()?.matches(":disabled"), "first receipt completed the whole broadcast");
  settleWatermark("b", "applied");
  await until(() => toasts.length === 1 && !!watermarkSwitch()?.matches(":enabled"),
    "matching applied receipts never finished the broadcast");
  requireThat(toasts[0].text.includes("confirmed on all 2") && !save(), "full success did not reflect both receipts");
  requireThat(localAliasWatermarkReads === 0, "watermark sent a request for the synthetic Loom Host entry");

  toasts.length = 0;
  await editPattern("After conflict");
  save()!.click();
  await until(() => watermarkWrites.length === 5, "second broadcast did not reach both receivers");
  settleWatermark("a", "applied");
  settleWatermark("b", "conflict");
  await until(() => alert().includes("confirmed on 1 device(s); 1 not confirmed"), "conflict was not reported as partial");
  requireThat(toasts.length === 0 && !save(), "partial broadcast was treated as successful or left a stale save enabled");
  reload()!.click();
  await until(() => !!save()?.matches(":enabled"), "reload did not restore the mixed-value form");
  save()!.click();
  await until(() => watermarkWrites.length === 6, "broadcasting the displayed value did not update B");
  requireThat(watermarkWrites[5].id === "b" && watermarkWrites[5].request.mark.pattern === "After conflict",
    "broadcast rewrote the already-matching A or didn't send the displayed value");
  settleWatermark("b", "applied");
  await until(() => toasts.length === 1, "readback of already-matching A was not included");

  toasts.length = 0;
  watermarkState.b.offline = true;
  reload()!.click();
  await until(() => watermark()?.textContent?.includes("Could not read watermark settings on 1") === true, "offline receiver was not reported");
  await editPattern("Available only");
  save()!.click();
  await until(() => watermarkWrites.length === 7, "broadcast did not reach the available receiver");
  requireThat(watermarkWrites[6].id === "a", "broadcast targeted offline B");
  settleWatermark("a", "applied");
  await until(() => alert().includes("confirmed on 1 device(s); 1 not confirmed"), "offline broadcast was not reported as partial");
  requireThat(toasts.length === 0 && watermarkState.b.snapshot.mark.pattern === "After conflict", "offline receiver was modified or counted as applied");

  reload()!.click();
  await until(() => !!watermarkSwitch()?.matches(":enabled"), "reload after a partial broadcast failed");
  await editPattern("Do not send");
  hideDeviceB = true;
  save()!.click();
  await until(() => alert().includes("paired device list changed"), "changed registration did not require a reload");
  requireThat(watermarkWrites.length === 7, "changed registration unexpectedly allowed writes");
  await until(() => [...targets()!.options].map(({ value }) => value).join(",") === "all,a",
    "one paired Otter and its Loom host did not leave exactly one device option");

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
