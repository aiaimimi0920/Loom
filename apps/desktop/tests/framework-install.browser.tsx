import { createRoot } from "react-dom/client";
import { ArtPanel } from "../src/components/art/ArtPanel";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { setLanguage, uiText } from "../src/i18n";
import { DEFAULT_LOOM_SETTINGS, type LoomFramework, type LoomMcpServer } from "../src/services/loomApi";

setLanguage("en");
const network = window.fetch.bind(window);
const frameworks: LoomFramework[] = [];
const uploads: string[] = [];
const catalogWrites: string[] = [];
let refreshes = 0;
const framework = { id: "process", qualifiedId: "neuro.official/process", name: "Process",
  description: "", installed: true, enabled: true, ready: true, readyDetail: "", version: "1.0.0" };
window.fetch = async (input, init) => {
  const path = String(input);
  if (!path.includes("/v1/")) return network(input, init);
  if (init?.method === "POST") {
    if (path.endsWith("/v1/arts/auto-update")) return Response.json({ updated: [] });
    if (path.endsWith("/v1/asset-library/catalog")) return Response.json({ items: [], nextAfter: null });
    if (path.endsWith("/v1/frameworks/workflow/install")) {
      catalogWrites.push(path);
      if (String(init.body) !== "{}") throw Error("Unexpected catalog request");
      if (catalogWrites.length === 1) return Response.json({ error: { message: "Artifact checksum mismatch" } }, { status: 400 });
      const selected = frameworks.find(f => f.qualifiedId === "workflow")!;
      selected.installed = true;
      selected.qualifiedId = "neuro.official/workflow";
      selected.publisher = { id: "neuro.official" };
      return Response.json({ framework: selected });
    }
    if (!path.endsWith("/v1/frameworks/install")) throw Error(`Unexpected write: ${path}`);
    const body = JSON.parse(String(init.body));
    if (Object.keys(body).join(",") !== "zipBase64") throw Error("Unexpected request schema");
    uploads.push(body.zipBase64);
    if (uploads.length === 1) return Response.json({ error: { message: "Admin access required" } }, { status: 403 });
    frameworks.push(framework);
    frameworks.push({ ...framework, id: "workflow", qualifiedId: "workflow", installed: false });
    frameworks.push({ ...framework, id: "workflow", qualifiedId: "alpha/workflow", name: "Alpha", publisher: { id: "alpha" }, installed: false });
    return Response.json({ framework });
  }
  if (path.endsWith("/v1/frameworks")) return Response.json({ frameworks });
  if (path.endsWith("/v1/settings")) return Response.json({ settings: DEFAULT_LOOM_SETTINGS });
  return Response.json({});
};

const button = (text: string) => [...document.querySelectorAll("button")].find(b => b.textContent?.trim() === text && !b.disabled);
const dialog = () => document.querySelector<HTMLElement>(".loom-framework-dialog");
async function until(check: () => boolean, message: string) {
  const deadline = performance.now() + 4000;
  while (!check()) {
    if (performance.now() > deadline) throw Error(message);
    await new Promise(resolve => setTimeout(resolve, 16));
  }
}
async function checkArtTabKeyboard() {
  const tabs = [...document.querySelectorAll<HTMLElement>('[role="tab"]')];
  const [installed, store] = tabs;
  if (!installed || !store || tabs.length !== 2 || installed.getAttribute("aria-selected") !== "true") {
    throw Error("Expected Installed and Store tabs with Installed selected");
  }
  installed.focus();
  for (const [key, from, expected] of [
    ["ArrowLeft", installed, store],
    ["ArrowRight", store, installed],
    ["End", installed, store],
    ["Home", store, installed],
  ] as const) {
    from.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    await until(() => {
      const panel = document.getElementById(expected.getAttribute("aria-controls") ?? "");
      return document.activeElement === expected && expected.getAttribute("aria-selected") === "true" &&
        from.getAttribute("aria-selected") === "false" && panel?.getAttribute("role") === "tabpanel" &&
        panel.getAttribute("aria-labelledby") === expected.id && !panel.hidden &&
        document.querySelectorAll('[role="tabpanel"]:not([hidden])').length === 1;
    }, `${key} did not activate and focus the expected Art tab and reveal its panel`);
  }
}

function select(file: File) {
  button(uiText("art.framework.installZip"))!.click();
  const input = dialog()!.querySelector<HTMLInputElement>("input[type=file]")!;
  const transfer = new DataTransfer();
  transfer.items.add(file);
  input.files = transfer.files;
  input.dispatchEvent(new Event("change", { bubbles: true }));
  if (input.value) throw Error("Same-file retry not possible");
}

async function searchRegistry(root: ReturnType<typeof createRoot>) {
  frameworks.push(framework);
  let reads = 0;
  const metadata = { dependencies: { framework: "process", mcpServers: [{ id: "sample" }] } };
  const tools = Array.from({ length: 32 }, (_, index) => ({
    id: `test-${index}`, name: index === 0 ? "Image" : `Images ${index}`,
    get metadata() { if (index === 1) ++reads; return metadata; },
  }));
  const render = (servers: LoomMcpServer[]) => root.render(<LoomUiProvider>
    <ArtPanel tools={tools} mcpServers={servers} workflows={[]} baseUrl={location.origin}
    refresh={async () => {}} pendingCreationRequest={null} onCreationRequestHandled={() => {}} /></LoomUiProvider>);
  render([]);
  const count = () => document.querySelectorAll(".art-registry-row").length;
  const pill = () => document.querySelectorAll<HTMLButtonElement>(".unified-secret-field__pill")[1];
  await until(() => count() === tools.length && !!pill(), "Installed Art fixture did not load");
  pill().click();
  await until(() => pill().getAttribute("aria-pressed") === "true", "Process filter not selected");
  const search = (value: string) => {
    const input = document.querySelector<HTMLInputElement>('input[type="search"]')!;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  };
  reads = 0;
  search("Images");
  await until(() => count() === tools.length - 1, "Registry search returned incorrect rows");
  if (reads !== 0) throw Error("Registry search recomputed metadata for an unchanged row");
  const [installed, store] = document.querySelectorAll<HTMLElement>('[role="tab"]');
  installed.focus();
  installed.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true, cancelable: true }));
  await until(() => store.getAttribute("aria-selected") === "true", "Store not selected");
  reads = 0;
  search("Other");
  store.dispatchEvent(new KeyboardEvent("keydown", { key: "Home", bubbles: true, cancelable: true }));
  await until(() => installed.getAttribute("aria-selected") === "true", "Registry not restored");
  if (reads !== 0 || count() !== tools.length - 1) throw Error("Store search invalidated installed Arts");

  const status = () => document.querySelector('.art-registry-row [title="sample"]')?.textContent;
  if (status() !== uiText("art.registry.mcpStatus.missing")) throw Error("Missing MCP not reported");
  setLanguage("zh-Hans");
  await until(() => status() === uiText("art.registry.mcpStatus.missing"), "Stale row language");
  render([{ id: "sample", name: "Sample", command: "fixture", enabled: false }]);
  await until(() => status() === uiText("art.registry.mcpStatus.disabled"), "Stale MCP status");
  setLanguage("en");
  frameworks.pop();
}

async function run() {
  const root = createRoot(document.getElementById("root")!);
  await searchRegistry(root);
  root.render(<LoomUiProvider key="install">
    <ArtPanel tools={[]} mcpServers={[]} workflows={[]} baseUrl={location.origin}
      refresh={async () => { ++refreshes; }} pendingCreationRequest={null} onCreationRequestHandled={() => {}} />
  </LoomUiProvider>);
  await until(() => !document.querySelector(".art-registry-row") && !!button(uiText("art.action.manageFrameworks")),
    "Cannot open framework management");
  await checkArtTabKeyboard();
  button(uiText("art.action.manageFrameworks"))!.click();
  await until(() => !!dialog()?.innerText.includes(uiText("art.framework.empty")), "Empty registry not shown");
  select(new File([], "empty.zip"));
  await until(() => !!dialog()?.innerText.includes(uiText("art.framework.packageEmpty")), "Empty ZIP not rejected");
  if (uploads.length) throw Error("Installing without a selected nonempty file");

  const file = new File(["PK"], "process.zip", { type: "application/zip" });
  select(file);
  await until(() => !!dialog()?.innerText.includes("Admin access required"), "Server refusal hidden");
  if (refreshes) throw Error("Refused upload reported as success");
  select(file);
  await until(() => refreshes === 1 && !!dialog()?.innerText.includes("1.0.0"), "Installed framework not shown");
  if (uploads.join(",") !== "UEs=,UEs=") throw Error("Unexpected uploaded bytes or automatic install");

  const action = (publisher: string, key: string) => {
    const row = [...dialog()!.querySelectorAll("tr")].find(r => r.innerText.includes(publisher));
    if (!row) throw Error(`Framework catalog row missing: ${publisher}`);
    return [...row.querySelectorAll("button")].find(b => b.textContent === uiText(key) && !b.disabled);
  };
  const workflow = uiText("art.framework.official.workflow");
  action(workflow, "art.action.install")!.click();
  await until(() => !!dialog()?.innerText.includes("Artifact checksum mismatch"), "Store failure hidden");
  if (action("Alpha", "art.action.install") || !action(workflow, "art.action.install")) throw Error("Unsafe same-ID catalog action");
  action(workflow, "art.action.install")!.click();
  await until(() => !!action(workflow, "art.action.uninstall"), "Selected catalog row did not install");
  if (action("Alpha", "art.action.uninstall") || catalogWrites.length !== 2 || uploads.length !== 2) throw Error("Untargeted framework mutation");
}
run().then(() => finish("PASS"), e => finish(String(e)));
function finish(result: string) { void network("/result", { method: "POST", body: result }); }
