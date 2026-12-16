// The synthetic daemon shares both gateway slots with the image management API.
import type { ImageChannel, ImageConfig } from "../src/services/loomApi/aiImages";
import type { AiStatus } from "../src/services/loomApi/aiModels";
import "../src/styles.css";
import "@neuro/ui/styles.css";

const configPath = "/v1/ai/images/config";
const origins: ImageConfig["origins"] = { gateway1: null, gateway2: null };
const tokens = { gateway1: false, gateway2: false };
let revision = 0;
let readId = "";
let conflict = false;
let config: ImageConfig = {
  version: 1, configId: "initial", enabled: false, granted: false, configured: false, hasToken: false,
  channel: "gateway1", model: "", polishModel: "", timeoutSeconds: 120, allowLocalAdmin: false,
  allowedDeviceIds: [], devices: [{ deviceId: "otter-1", name: "Fixture Otter" }],
  reason: "gateway_unconfigured", verification: "unverified", baseUrl: null, origins,
  limits: {
    maxReferences: 4, maxSide: 4096, maxImageBytes: 12582912, maxInputBytes: 25165824,
    maxOutputBytes: 33554432, formats: ["png"], maxLayers: 6, maxPromptBytes: 4096, maxDecodedBytes: 268435456,
  },
};

function rotate() {
  config.configId = "grant-" + ++revision;
}

export function syncImageGateway(channel: ImageChannel, status: AiStatus, body: Record<string, unknown>) {
  const url = status.configured ? status.base_url ?? null : null;
  const changed = origins[channel] !== url;
  origins[channel] = url;
  tokens[channel] = status.has_token;
  if (changed || (config.channel === channel && (body.authToken || body.clearAuthToken))) rotate();
  if (config.channel === channel) {
    config.baseUrl = url;
    config.configured = Boolean(url);
    config.hasToken = status.has_token;
    if (changed && config.granted) config.enabled = false;
    config.reason = !url ? "gateway_unconfigured" : config.granted && !config.enabled ? "gateway_changed" : null;
  }
  readId = "";
}

export function imageResponse(path: string, method: string, body: Record<string, unknown> | undefined) {
  if (path === configPath && method === "GET") {
    readId = config.configId;
    return Response.json(config);
  }
  if (path === configPath && method === "PUT" && body) {
    if (conflict || readId !== config.configId || body.expectedConfigId !== config.configId) {
      return Response.json({ message: "private diagnostic" }, { status: 409 });
    }
    const channel = body.channel as ImageChannel;
    const baseUrl = origins[channel];
    if (body.enabled && !baseUrl) throw Error("Image grant without an origin");
    config = {
      ...config, ...body, channel, baseUrl, hasToken: tokens[channel], configured: Boolean(baseUrl),
      granted: body.enabled === true, reason: baseUrl ? null : "gateway_unconfigured",
    };
    rotate();
    return Response.json(config);
  }
  throw Error("Unexpected image API call");
}

type Until = <T>(check: () => T | null | undefined | false, label: string) => Promise<T>;

function checkLayout(panel: HTMLElement, form: HTMLFormElement) {
  if (panel.querySelectorAll(".n-button--primary").length !== 1 ||
      form.querySelector('button.n-button--primary[type="submit"]')?.textContent !== "Save" ||
      form.querySelectorAll('button:not([type="button"])').length !== 1 ||
      !document.querySelector<HTMLElement>(".ai-dual-route-bar")?.offsetHeight) {
    throw Error("Unified gateway lost its routes or sole Save action");
  }
  for (const width of [840, 360]) {
    panel.style.width = `${width}px`;
    for (const node of [panel, ...panel.querySelectorAll<HTMLElement>(".settings-network-row, .ai-channel-bar, .ai-installed-row")]) {
      if (node.scrollWidth > node.clientWidth + 1) {
        throw Error(`${node.className} overflow at ${width}px: ${node.scrollWidth}/${node.clientWidth}`);
      }
    }
  }
  panel.style.removeProperty("width");
}

export async function checkImageAccess(
  until: Until,
  button: (text: string) => HTMLButtonElement | undefined,
  calls: Array<{ path: string; body: Record<string, unknown> }>,
  setValue: (input: HTMLInputElement, value: string) => void,
) {
  const panel = document.querySelector<HTMLElement>("#ai .ai-gateway-panel")!;
  const form = panel.querySelector<HTMLInputElement>('input[type="password"]')!.form!;
  const input = (label: string) => form.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!;
  const select = form.querySelector<HTMLSelectElement>('select[aria-label="Image model"]')!;
  const pill = (channel: ImageChannel) => form.querySelector<HTMLButtonElement>(`[data-channel="${channel}"]`)!;
  const row = (model: string) => [...panel.querySelectorAll<HTMLElement>(".ai-installed-row")]
    .find((el) => el.querySelector("strong")?.textContent === model);
  const badge = (el?: HTMLElement) => el && [...el.querySelectorAll(".n-badge")].some((b) => b.textContent === "Image");
  const writes = () => calls.filter(({ path }) => path === configPath);
  const settled = () => !pill("gateway2").disabled;
  const click = async (label: string, model?: string) => {
    const action = await until(() => {
      const el = model ? [...row(model)?.querySelectorAll("button") ?? []].find((b) => b.textContent === label) : button(label);
      return el && !el.disabled ? el : null;
    }, "missing enabled " + label);
    action.click();
  };
  const choose = async (channel: ImageChannel) => {
    await until(settled, "channel still busy");
    pill(channel).click();
    await until(() => pill(channel).getAttribute("aria-pressed") === "true"
      && input("Gateway URL").value === origins[channel], "channel did not restore its origin");
  };
  const saved = async (model: string) => {
    await until(() => settled() && config.enabled && config.model === model && select.value === model
      && badge(pill("gateway2")) && badge(row(model)), "missing grant or badge for " + model);
  };

  if (writes().length || select.value || input("Polish model") || form.querySelector(".n-multi-select")
    || [...select.options].map((o) => o.value).join(",") !== ",qwen-4200,deepseek-4200") {
    throw Error("Image settings were preselected or did not share the gateway catalog");
  }
  select.value = "deepseek-4200";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  const polish = await until(() => input("Polish model"), "polish model did not appear");
  checkLayout(panel, form);
  setValue(polish, "bad" + String.fromCharCode(1) + "model");
  await until(() => button("Save")?.disabled && polish.getAttribute("aria-invalid") === "true"
    && form.querySelector(".n-field-error"), "control character was accepted in polish ID");
  setValue(polish, " gpt-6.3-astra ");
  setValue(input("Gateway URL"), "http://127.0.0.1:4200/proxy/v1");
  setValue(input("API key"), "replacement-key");
  const before = config.configId;
  await click("Save");
  await saved("deepseek-4200");
  const payload = writes()[0].body;
  if (writes().length !== 1 || payload.expectedConfigId === before || payload.channel !== "gateway2"
      || payload.allowLocalAdmin !== true || payload.enabled !== true || payload.timeoutSeconds !== 120
      || payload.polishModel !== "gpt-6.3-astra" || config.allowedDeviceIds.length
      || config.baseUrl !== "http://127.0.0.1:4200/proxy" || input("API key").value) {
    throw Error("Unified save lost the rotated nonce, origin, model or caller scope");
  }

  await click("Set Image", "qwen-4200");
  await saved("qwen-4200");
  if (writes().length !== 2 || badge(row("deepseek-4200")) || config.polishModel !== "gpt-6.3-astra") {
    throw Error("Single-click image selection lost polish or left duplicate badges");
  }

  await choose("gateway1");
  if (!form.textContent?.includes("(Active on API Gateway 2)") || select.value || input("Polish model")) {
    throw Error("Other channel leaked its selected image or hid the owner");
  }
  const oldId = config.configId;
  setValue(input("Gateway URL"), "https://gateway.invalid/changed");
  await click("Save");
  await until(() => oldId !== config.configId && settled(), "chat-only change was not saved");
  if (writes().length !== 2 || !config.enabled || config.channel !== "gateway2" || config.model !== "qwen-4200") {
    throw Error("Chat-only save changed another gateway's grant");
  }
  const search = document.querySelector<HTMLInputElement>(".loom-settings-search input")!;
  setValue(search, "Otter Images");
  (await until(() => [...document.querySelectorAll<HTMLElement>('[role="option"]')]
    .find((el) => el.textContent?.includes("Otter Images")), "missing image settings search result")).click();
  await until(() => pill("gateway2").getAttribute("aria-pressed") === "true" && select.value === "qwen-4200",
    "image search did not open the owning gateway");
  await click("Disable");
  await until(() => !config.granted && settled(), "one-click revoke failed");
  const denial = writes().at(-1)!.body;
  if (denial.enabled !== false || denial.allowLocalAdmin !== false || config.allowedDeviceIds.length ||
      select.value || input("Polish model") || badge(pill("gateway2")) || badge(row("qwen-4200"))) {
    throw Error("Disable retained approval, polish, or badges");
  }

  // Remote opt-in is scoped to the current destination, never inherited by a new URL.
  await click("Set Image", "deepseek-4200");
  await saved("deepseek-4200");
  const trigger = form.querySelector<HTMLButtonElement>(".n-select-trigger")!;
  trigger.click();
  (await until(() => document.querySelector<HTMLInputElement>('.n-multi-list input[type="checkbox"]'),
    "device choices missing")).click();
  await until(() => trigger.textContent?.includes("Selected: 1"), "device opt-in failed");
  trigger.click();
  await click("Save");
  await until(() => settled() && config.allowedDeviceIds.join() === "otter-1", "explicit opt-in not saved");
  setValue(input("Gateway URL"), "4201");
  await until(() => trigger.textContent?.includes("Selected: 0"), "device selection leaked across origins");
  await click("Save");
  await until(() => settled() && config.baseUrl === "http://127.0.0.1:4201" && config.enabled
    && !config.allowedDeviceIds.length, "stale remote access survived an origin change");

  await click("Delete", "deepseek-4200");
  await until(() => settled() && !config.granted && !row("deepseek-4200") && !select.value,
    "deleting an image model did not revoke it");
  config.devices = [];
  rotate();
  conflict = true;
  await click("Set Image", "qwen-4200");
  await until(() => settled() && form.querySelector('[role="alert"]'), "conflict was not reported");
  if (config.granted || form.textContent?.includes("private diagnostic") || badge(pill("gateway2"))) {
    throw Error("Conflict leaked a diagnostic or displayed a false grant");
  }
  conflict = false;
  await click("Set Image", "qwen-4200");
  await saved("qwen-4200");
  if (form.querySelector(".n-multi-select") || form.textContent?.includes("Allowed devices")) {
    throw Error("Empty device registry left a dead row");
  }
  // Another management window revokes while this panel still shows a selected image.
  const priorWrites = writes().length;
  config = { ...config, enabled: false, granted: false, allowLocalAdmin: false };
  rotate();
  await click("Save");
  await until(() => settled() && !select.value && form.querySelector('[role="alert"]'),
    "concurrent revocation was not reconciled");
  if (config.granted || writes().length !== priorWrites) throw Error("stale Save resurrected a revoked grant");
  await click("Set Image", "qwen-4200");
  await saved("qwen-4200");
  await click("Clear channel");
  await until(() => settled() && !config.granted && !origins.gateway2 && !select.value, "clear did not revoke");
  if (calls.some(({ path, body }) => path.startsWith("/v1/ai/images/") &&
      (path !== configPath || "operations" in body || "authToken" in body || "baseUrl" in body))) {
    throw Error("Unexpected image probe, credential, or payload");
  }
}
