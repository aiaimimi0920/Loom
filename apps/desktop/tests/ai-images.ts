// Browser fixture owned by the AI Models suite. All network traffic is synthetic.
import type { ImageConfig } from "../src/services/loomApi/aiImages";

const configPath = "/v1/ai/images/config";
const modelsPath = "/v1/ai/images/models";
const origins = { gateway1: "https://gateway.invalid", gateway2: "http://127.0.0.1:4200" };
let config: ImageConfig = {
  version: 1, configId: "initial", enabled: false, granted: false, configured: true, hasToken: false,
  channel: "gateway1", model: "", timeoutSeconds: 120, allowLocalAdmin: false,
  operations: [], allowedDeviceIds: [], devices: [{ deviceId: "otter-1", name: "Fixture Otter" }],
  reason: null, verification: "unverified", baseUrl: origins.gateway1, origins,
  limits: {
    maxReferences: 4, maxSide: 4096, maxImageBytes: 12582912, maxInputBytes: 25165824,
    maxOutputBytes: 33554432, formats: ["png"], maxLayers: 6, maxPromptBytes: 4096, maxDecodedBytes: 268435456,
  },
};
let denyProbe = false;
let conflict = false;
let probeResolve: (() => void) | null = null;
let holdProbe = false;

export async function imageResponse(path: string, method: string, body: Record<string, unknown> | undefined) {
  if (path === configPath && method === "GET") return Response.json(config);
  if (path === configPath && method === "PUT" && body) {
    if (conflict || body.expectedConfigId !== config.configId) return Response.json({}, { status: 409 });
    const channel = body.channel as ImageConfig["channel"];
    config = {
      ...config, ...body, configId: config.configId + "-updated",
      channel, baseUrl: origins[channel], hasToken: channel === "gateway2", granted: body.enabled === true,
    };
    return Response.json(config);
  }
  if (path === modelsPath && method === "POST") {
    if (denyProbe) return Response.json({ message: "private diagnostic" }, { status: 403 });
    if (holdProbe) await new Promise<void>((resolve) => { probeResolve = resolve; });
    return Response.json({ data: [{ id: "image-fixture" }, { id: "second-fixture" }] });
  }
  throw Error("Unexpected image API call");
}

type Until = <T>(check: () => T | null | undefined | false, label: string) => Promise<T>;

export async function checkImageAccess(
  until: Until,
  button: (text: string) => HTMLButtonElement | undefined,
  calls: Array<{ path: string; body: Record<string, unknown> }>,
) {
  const tab = [...document.querySelectorAll<HTMLElement>('#ai [role="tab"]')]
    .find((el) => el.textContent === "Otter Images");
  if (!tab) throw Error("Image settings missing from AI Models");
  tab.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  const panel = await until(() => document.querySelector<HTMLElement>(".ai-image-form"), "no image settings");
  const imageCalls = () => calls.filter(({ path }) => path.startsWith("/v1/ai/images/"));
  const save = "Authorize and save";
  const probe = "Test connection and list models";
  const select = (label: string, value: string) => {
    const input = panel.querySelector<HTMLSelectElement>(`select[aria-label="${label}"]`)!;
    input.value = value;
    input.dispatchEvent(new Event("change", { bubbles: true }));
  };
  const click = async (label: string) => {
    (await until(() => {
      const el = button(label);
      return el && !el.disabled ? el : null;
    }, `missing enabled ${label}`)).click();
  };
  const edit = () => panel.querySelector<HTMLInputElement>('input[value="edit"]')!;
  const admin = () => panel.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
  if (imageCalls().length || !button(save)?.disabled || edit().checked || admin().checked) {
    throw Error("Opening the image panel must not probe, authorize, or submit");
  }
  if (!panel.textContent?.includes("Image capabilities unverified") || !panel.textContent.includes("4096 px")) {
    throw Error("Image permissions were not distinguished from transport limits");
  }
  select("Image gateway", "gateway2");
  await until(() => panel.textContent?.includes(origins.gateway2), "missing selected gateway origin");
  denyProbe = true;
  await click(probe);
  await until(() => panel.textContent?.includes("Access denied"), "denied probe was not explained");
  if (panel.textContent?.includes("private diagnostic") || !button(save)?.disabled) {
    throw Error("Denied probe exposed details or allowed a grant");
  }
  denyProbe = false;
  await click(probe);
  await until(() => panel.textContent?.includes("2 models listed"), "model directory was not returned");
  if (imageCalls().length !== 2 || imageCalls().some(({ path, body }) =>
    path !== modelsPath || JSON.stringify(body) !== '{"channel":"gateway2"}')) {
    throw Error("Image discovery forwarded credentials, settings, or image content");
  }
  const model = panel.querySelector<HTMLSelectElement>('select[aria-label="Image model"]')!;
  if (model.value || !button(save)?.disabled) throw Error("First available model was automatically selected");
  select("Image model", "image-fixture");
  edit().click();
  if (!button(save)?.disabled) throw Error("Grant was enabled with no callers");
  admin().click();
  conflict = true;
  await click(save);
  await until(() => panel.textContent?.includes("Configuration changed"), "stale access was not rejected");
  if (config.enabled || button("Revoke image access")) throw Error("False success for a stale grant");
  conflict = false;
  await click("Reload settings");
  const current = await until(() => {
    const form = document.querySelector<HTMLElement>(".ai-image-form");
    return form?.querySelector<HTMLSelectElement>('select[aria-label="Image gateway"]')?.value === "gateway1" && form;
  }, "reload failed");
  const gateway = current.querySelector<HTMLSelectElement>('select[aria-label="Image gateway"]')!;
  gateway.value = "gateway2";
  gateway.dispatchEvent(new Event("change", { bubbles: true }));
  await click(probe);
  const modelSelect = await until(() =>
    current.querySelector<HTMLSelectElement>('select[aria-label="Image model"]:enabled'), "model list missing");
  modelSelect.value = "image-fixture";
  modelSelect.dispatchEvent(new Event("change", { bubbles: true }));
  current.querySelector<HTMLInputElement>('input[value="edit"]')!.click();
  current.querySelector<HTMLInputElement>('input[type="checkbox"]')!.click();
  await click(save);
  await until(() => config.enabled && button("Revoke image access"), "grant was not persisted");
  const payload = imageCalls().at(-1)!.body;
  if (config.channel !== "gateway2" || config.model !== "image-fixture" || !config.allowLocalAdmin ||
      config.operations.join() !== "edit" || config.allowedDeviceIds.length ||
      "authToken" in payload || "baseUrl" in payload || payload.expectedConfigId !== "initial") {
    throw Error("Image grant changed scope or leaked secrets");
  }
  holdProbe = true;
  await click(probe);
  const release = await until(() => probeResolve, "probe should be held");
  await click("Revoke image access");
  await until(() => !config.enabled && !button("Revoke image access"), "revocation waited for discovery");
  release();
  await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
  if (config.allowLocalAdmin || config.allowedDeviceIds.length || config.operations.length ||
      !modelSelect.disabled || !button(save)?.disabled) {
    throw Error("Late discovery restored a revoked grant");
  }
}
