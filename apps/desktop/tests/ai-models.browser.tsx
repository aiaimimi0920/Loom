import { createRoot } from "react-dom/client";
import { checkCapabilityReads } from "./capability-reads";
import { checkImageAccess, imageResponse, syncImageGateway } from "./ai-images";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { SettingsNavigationProvider, SettingsSearch, SettingsSubheaderBar } from "../src/components/settings/SettingsNavigation";
import { SettingsPanel } from "../src/components/settings/SettingsPanel";
import { setLanguage } from "../src/i18n/index";
import { setNativeDisplayVisible } from "../src/services/displayPolling";
import { DEFAULT_LOOM_SETTINGS, type LoomSnapshot } from "../src/services/loomApi";
import type { AiModelInventory, AiStatus, CapabilityModelBinding } from "../src/services/loomApi/aiModels";

const inventory: AiModelInventory = {
  settings: {
    mode: "auto",
    idleSeconds: 300,
    local: { source: "managed", model: "qwen2.5-1.5b-instruct-q4_k_m.gguf" },
    gatewayModels: ["gpt-4o-mini"],
    externalModels: ["gpt-4o-mini"],
    capabilityModels: {
      "fixture/package-0": {
        kind: "external",
        model: "gpt-4o-mini",
        origin: "http://127.0.0.1:11434",
      },
    },
  },
  localReady: true,
  runtimeAvailable: true,
  nativeDownloadEngine: true,
  runtimeDownloadAvailable: true,
  runtime: { state: "stopped", idleRemainingSeconds: null },
  models: [{ name: "qwen2.5-1.5b-instruct-q4_k_m.gguf", bytes: 1_117_320_736 }],
  recommendations: [
    {
      id: "qwen25-15b",
      name: "Qwen2.5 1.5B Instruct",
      family: "Qwen",
      params: "1.5B",
      quant: "Q4_K_M",
      category: "translation",
      file: "qwen2.5-1.5b-instruct-q4_k_m.gguf",
      bytes: 1_117_320_736,
      sha256: "6".repeat(64),
    },
    {
      id: "qwen3-4b",
      name: "Qwen3 4B",
      family: "Qwen",
      params: "4B",
      quant: "Q4_K_M",
      category: "general",
      file: "Qwen3-4B-Q4_K_M.gguf",
      bytes: 2_497_280_640,
      sha256: "a".repeat(64),
    },
  ],
  download: null,
};

const gateway: AiStatus = { configured: false, has_token: false };
const plugins = ["Broker fixture", "Non-broker fixture"].map((name, index) => ({
  qualifiedId: `fixture/package-${index}`,
  publisherId: "fixture",
  packageId: `package-${index}`,
  name,
  description: `${name} capability`,
  enabledIntent: false,
  status: "installed_disabled",
  requestedPermissions: index === 0 ? ["loom.network.brokered"] : [],
  versions: [{ version: "1.0.0", digest: "0".repeat(64), relativePath: "", trustStatus: "trusted", installedAt: "", requestedPermissions: [] }],
  runtimeFailures: { count: 0 },
}));

const calls: Array<{ path: string; body: Record<string, unknown> }> = [];
let routingReads = 0, statusReads = 0;
const network = window.fetch.bind(window);
window.fetch = async (input, init) => {
  const path = String(input).replace(location.origin, "");
  const body = init?.body ? JSON.parse(String(init.body)) : undefined;
  if (body) calls.push({ path, body });
  if (path.startsWith("/v1/ai/images/")) return imageResponse(path, init?.method ?? "GET", body);
  switch (path) {
    case "/v1/settings":
      return Response.json({ settings: DEFAULT_LOOM_SETTINGS });
    case "/v1/runtime/app-paths":
      return Response.json({}, { status: 503 });
    case "/v1/capability-plugins/catalog":
      return Response.json({ configured: false, packages: [] });
    case "/v1/capability-plugins/grants":
      return Response.json({ grants: [] });
    case "/v1/capability-plugins":
      return Response.json({
        plugins,
        diskBytesByPlugin: {},
        requiredFeaturesByPlugin: { [plugins[0].qualifiedId]: ["model-broker.v1"] },
      });
    case "/v1/ai/status":
      ++statusReads;
      return Response.json({
        ...gateway,
        routing: { mode: inventory.settings.mode, localReady: inventory.localReady },
      });
    case "/v1/ai/routing":
      if (init?.method === "PUT") inventory.settings = { ...inventory.settings, ...body };
      else ++routingReads;
      return Response.json(inventory);
    case "/v1/ai/capability-model": {
      const qid = String(body.qualifiedId);
      inventory.settings.capabilityModels = inventory.settings.capabilityModels ?? {};
      if (body.binding) {
        inventory.settings.capabilityModels[qid] = body.binding as CapabilityModelBinding;
      } else {
        delete inventory.settings.capabilityModels[qid];
      }
      return Response.json(inventory);
    }
    case "/v1/ai/config":
      Object.assign(gateway, {
        configured: true,
        has_token: !body.clearAuthToken && Boolean(body.authToken || gateway.has_token),
        model: body.defaultModel,
        base_url: body.baseUrl,
      });
      syncImageGateway("gateway1", gateway, body);
      return Response.json(gateway);
    case "/v1/ai/secondary-config":
      inventory.secondaryGateway = {
        configured: Boolean(body.enabled),
        has_token: body.clearAuthToken
          ? false
          : Boolean(body.authToken || inventory.secondaryGateway?.has_token),
        base_url: String(body.baseUrl ?? ""),
        model: body.enabled ? String(body.defaultModel ?? "qwen-4200") : undefined,
      };
      syncImageGateway("gateway2", inventory.secondaryGateway, body);
      return Response.json(inventory);
    case "/v1/ai/secondary-models":
      inventory.secondaryGateway = {
        configured: true,
        has_token: Boolean(body?.authToken || inventory.secondaryGateway?.has_token),
        base_url: String(body?.baseUrl ?? "http://127.0.0.1:4200"),
        model: "qwen-4200",
      };
      inventory.settings.secondaryGatewayModels = ["qwen-4200", "deepseek-4200"];
      syncImageGateway("gateway2", inventory.secondaryGateway, body);
      return Response.json({ models: ["qwen-4200", "deepseek-4200"], inventory });
    case "/v1/ai/test":
      return Response.json({ ok: true, model: body.model ?? gateway.model, source: body.mode });
    case "/v1/ai/local-models/download":
      inventory.download = {
        id: "fixture-download",
        state: "downloading",
        downloadEngine: "libaria2",
        file: "Qwen3-4B-Q4_K_M.gguf",
        receivedBytes: 1_000_000_000,
        totalBytes: 2_000_000_000,
        speedBytesPerSec: 42_000_000,
        message: null,
      };
      return Response.json(inventory.download);
    case "/v1/ai/local-models/pause":
      inventory.download!.state = body.paused ? "paused" : "downloading";
      return Response.json(inventory.download);
    case "/v1/ai/local-models/cancel":
      inventory.download!.state = "cancelled";
      return Response.json(inventory.download);
    default:
      return network(input, init);
  }
};

const root = createRoot(document.getElementById("root")!);
const snapshot: LoomSnapshot = {
  baseUrl: location.origin,
  connectionState: "online",
  tools: [],
  capabilities: [],
  workflows: [],
  pythonArts: [],
  mcpServers: [],
  hookBridge: null,
  error: null,
  health: null,
  status: null,
  checkedAt: "",
  settings: { root: "", tea: "", hook: "", talk: "" },
};

const byText = (selector: string, text: string) =>
  [...document.querySelectorAll<HTMLElement>(selector)].find(
    (node) => !node.closest("[hidden]") && node.textContent?.trim() === text,
  );
const panelButton = (text: string) =>
  byText('#ai [role="tabpanel"][data-state="active"] button', text) as HTMLButtonElement | undefined;
const enabledPanelButton = (text: string) => {
  const btn = panelButton(text);
  return btn?.matches(":enabled") ? btn : undefined;
};

async function until<T>(check: () => T | null | undefined | false, label: string): Promise<T> {
  const deadline = performance.now() + 5000;
  let value;
  while (!(value = check())) {
    if (performance.now() > deadline) throw Error(label);
    await new Promise((resolve) => setTimeout(resolve, 16));
  }
  return value;
}

function setValue(input: HTMLInputElement, value: string) {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

async function run() {
  setLanguage("en");
  await checkCapabilityReads(root, until);
  root.render(
    <LoomUiProvider>
      <SettingsNavigationProvider>
        <SettingsSearch />
        <SettingsSubheaderBar />
        <SettingsPanel snapshot={snapshot} />
      </SettingsNavigationProvider>
    </LoomUiProvider>,
  );

  // 1. Capabilities panel: verify inline AI model package selector only appears on AI-enabled capability.
  (
    await until(() => {
      const tab = byText('[role="tab"]', "Capabilities");
      return tab?.matches(":enabled") && tab;
    }, "capabilities tab missing")
  ).click();

  const brokerCard = await until(
    () =>
      [...document.querySelectorAll(".capability-card")].find(
        (card) => card.querySelector("h3")?.textContent === "Broker fixture",
      ),
    "broker capability card missing",
  );
  const nonBrokerCard = await until(
    () => [...document.querySelectorAll(".capability-card")].find(
      (card) => card.querySelector("h3")?.textContent === "Non-broker fixture",
    ),
    "non-broker capability card missing",
  );
  if (nonBrokerCard.querySelector("select")) {
    throw Error("non-broker capability unexpectedly rendered a model selector");
  }
  const modelSelect = await until(
    () => {
      const select = brokerCard.querySelector<HTMLSelectElement>("select");
      return select && !select.disabled ? select : null;
    },
    "broker capability model selector missing",
  );
  await until(() => modelSelect.value.startsWith("external:"), "existing local binding was shown as a Gateway model");
  if (modelSelect.selectedOptions[0]?.value === "gateway:gpt-4o-mini") {
    throw Error("local and Gateway options share an identity");
  }
  modelSelect.value = "gateway:gpt-4o-mini";
  modelSelect.dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () => inventory.settings.capabilityModels?.["fixture/package-0"]?.kind === "gateway" && !modelSelect.disabled,
    "operator could not switch from the external loopback binding to the same-named Gateway model",
  );
  modelSelect.value = "managed:qwen2.5-1.5b-instruct-q4_k_m.gguf";
  modelSelect.dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () =>
      inventory.settings.capabilityModels?.["fixture/package-0"]?.kind === "managed" &&
      inventory.settings.capabilityModels?.["fixture/package-0"]?.model ===
        "qwen2.5-1.5b-instruct-q4_k_m.gguf",
    "capability model binding was not saved",
  );

  // 2. Navigate to AI Models section and verify route mode auto-save + libaria2 engine download + pause/cancel.
  (
    await until(() => {
      const tab = byText('[role="tab"]', "AI Models");
      return tab?.matches(":enabled") && tab;
    }, "AI Models nav tab missing")
  ).click();

  const aiTabs = await until(() => {
    const list = document.querySelectorAll('#ai [role="tab"]');
    return list.length > 0 ? list : null;
  }, "AI tabs missing");
  if (aiTabs.length !== 2 || !aiTabs[0].textContent?.startsWith("Local Models") ||
      aiTabs[1].textContent !== "API Gateway" || byText('#ai [role="tab"]', "Otter Images")) {
    throw Error("expected only the Local Models and API Gateway tabs");
  }

  const routeSelects = await until(() => {
    const selects = document.querySelectorAll<HTMLSelectElement>("#ai .ai-settings__route-select");
    return selects.length === 2 ? selects : null;
  }, "dual route selects missing");
  routeSelects[0].value = "gateway1";
  routeSelects[0].dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () => inventory.settings.primaryRoute === "gateway1" && !routeSelects[0].disabled,
    "primaryRoute gateway1 not saved",
  );
  routeSelects[1].value = "gateway2";
  routeSelects[1].dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () => inventory.settings.fallbackRoute === "gateway2" && !routeSelects[1].disabled,
    "fallbackRoute gateway2 not saved",
  );

  (
    await until(
      () => panelButton("Download")?.matches(":enabled") && panelButton("Download"),
      "catalog Download button missing",
    )
  ).click();

  await until(
    () =>
      document.querySelector("#ai .ai-download-card")?.textContent?.includes("libaria2 Engine") &&
      Boolean(document.querySelector('#ai [role="progressbar"]')),
    "libaria2 download progress card not displayed",
  );

  await until(() => enabledPanelButton("Pause"), "Pause button missing");
  setNativeDisplayVisible(false);
  const before = [routingReads, statusReads];
  inventory.download!.receivedBytes = 1_500_000_000;
  await new Promise(resolve => setTimeout(resolve, 1200));
  if (routingReads !== before[0] || statusReads !== before[1]) throw Error("hidden AI settings kept polling");
  setNativeDisplayVisible(true);
  await until(() => document.querySelector('#ai [role="progressbar"]')?.getAttribute("aria-valuenow") === "1500000000",
    "restoring the panel did not pick up download progress");
  if (routingReads !== before[0] + 1 || statusReads !== before[1] + 1) throw Error("AI restore replayed polls");
  (await until(() => enabledPanelButton("Pause"), "Pause button missing")).click();
  await until(() => inventory.download?.state === "paused", "download did not pause");
  (await until(() => enabledPanelButton("Resume"), "Resume button missing")).click();
  await until(() => inventory.download?.state === "downloading", "download did not resume");
  (await until(() => enabledPanelButton("Cancel"), "Cancel button missing")).click();
  await until(
    () => inventory.download?.state === "cancelled" && !document.querySelector('#ai [role="progressbar"]'),
    "download did not cancel",
  );

  // 3. Gateway tab: origin validation, secret handling, test, and key clearing.
  const gatewayTab = await until(() => byText('#ai [role="tab"]', "API Gateway"), "gateway tab missing");
  gatewayTab.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));

  const password = await until(
    () => document.querySelector<HTMLInputElement>('#ai [role="tabpanel"]:not([hidden]) input[type="password"]'),
    "gateway password field missing",
  );
  const form = password.form!;
  const inputs = form.querySelectorAll<HTMLInputElement>("input");
  setValue(inputs[0], "https://gateway.invalid/v1?key=invalid");
  setValue(password, "fixture-secret");
  setValue(inputs[2], "fixture-model");
  await until(() => inputs[0].getAttribute("aria-invalid") === "true" && panelButton("Save")?.disabled,
    "gateway URL with a query was accepted");

  setValue(inputs[0], "https://gateway.invalid/v1");
  const submit = await until(
    () => form.querySelector<HTMLButtonElement>('button[type="submit"]:enabled'),
    "valid gateway origin was rejected",
  );
  form.requestSubmit(submit);
  await until(() => gateway.has_token && Boolean(panelButton("Clear saved key")), "saved gateway not active");

  const saves = calls.filter(({ path }) => path === "/v1/ai/config");
  if (saves.length !== 1 || saves[0].body.authToken !== "fixture-secret"
    || saves[0].body.baseUrl !== "https://gateway.invalid" || saves[0].body.defaultModel !== "fixture-model") {
    throw Error("gateway key was not sent once on save");
  }
  if (document.querySelector<HTMLInputElement>('#ai input[type="password"]')?.value) {
    throw Error("gateway key remained in input");
  }

  (await until(() => enabledPanelButton("Clear saved key"), "Clear saved key disabled")).click();
  await until(() => !gateway.has_token, "clear saved key was not persisted");

  // 4. Unified Gateway Channel 2: port-only shorthand ("4200") + optional API key + Fetch Models + no tab snap-back.
  const channel2Btn = await until(
    () =>
      [...document.querySelectorAll<HTMLButtonElement>("#ai .ai-channel-pill")].find((btn) =>
        btn.textContent?.includes("Gateway 2") && !btn.disabled,
      ),
    "Gateway 2 pill button missing",
  );
  channel2Btn.click();
  await until(() => channel2Btn.getAttribute("data-active") === "true", "Gateway 2 channel not active");

  const ch2Inputs = form.querySelectorAll<HTMLInputElement>("input");
  setValue(ch2Inputs[0], "4200");
  setValue(ch2Inputs[1], "local-4200-key");
  (await until(() => enabledPanelButton("Fetch Models"), "Fetch Models button disabled for port 4200")).click();
  await until(
    () =>
      inventory.secondaryGateway?.configured === true &&
      inventory.secondaryGateway?.has_token === true &&
      inventory.secondaryGateway?.base_url === "http://127.0.0.1:4200" &&
      Boolean(byText("#ai .ai-installed-row strong", "deepseek-4200")),
    "port 4200 models were not fetched into Gateway 2",
  );
  await until(() => enabledPanelButton("Fetch Models"), "Gateway 2 fetch did not settle");

  await checkImageAccess(until, panelButton, calls, setValue);

  // Switch back to Local Models tab and verify polling does NOT snap back.
  const localTab = await until(
    () =>
      [...document.querySelectorAll<HTMLElement>('#ai [role="tab"]')].find((el) =>
        el.textContent?.includes("Local Models"),
      ),
    "Local Models tab missing",
  );
  localTab.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await until(() => localTab.getAttribute("data-state") === "active", "Local Models tab did not activate");
  // Give the next poll data that would select Gateway on initial load, and wait for its UI effect.
  inventory.models = [];
  inventory.settings = { ...inventory.settings, primaryRoute: "gateway2", fallbackRoute: "gateway1" };
  await until(() => routeSelects[0].value === "gateway2", "updated routing was not applied by a poll");
  if (localTab.getAttribute("data-state") !== "active") {
    throw Error("polling snapped active tab away from Local Models");
  }
}

try {
  await run();
  await network("/result", { method: "POST", body: "PASS" });
} catch (error) {
  await network("/result", { method: "POST", body: String(error) });
} finally {
  root.unmount();
}
