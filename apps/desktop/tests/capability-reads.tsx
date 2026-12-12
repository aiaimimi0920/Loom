// Exercise the real panel with independently delayed daemon responses, including ignored aborts.
import type { Root } from "react-dom/client";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { CapabilityExtensionsPanel } from "../src/components/settings/capabilities/CapabilityExtensionsPanel";
import { AppToastViewport } from "../src/components/feedback/AppFeedback";
import { setNativeDisplayVisible } from "../src/services/displayPolling";

type Until = <T>(check: () => T | null | undefined | false, label: string) => Promise<T>;
const pending = () => {
  let respond!: (response: Response) => void;
  const response = new Promise<Response>((resolve) => { respond = resolve; });
  return { response, respond };
};

export async function checkCapabilityReads(root: Root, until: Until) {
  const fallback = window.fetch;
  const render = (id: string, online = true) => root.render(
    <LoomUiProvider>
      <AppToastViewport />
      <CapabilityExtensionsPanel baseUrl={location.origin + "/" + id} online={online} />
    </LoomUiProvider>,
  );
  const plugin = {
    qualifiedId: "fixture/reader", publisherId: "fixture", packageId: "reader",
    enabledIntent: false, status: "installed_disabled", requestedPermissions: ["hook.unit.image.read"],
    versions: [{ version: "1.0.0", digest: "a".repeat(64), requestedPermissions: ["hook.unit.image.read"] }],
    runtimeFailures: { count: 0 },
  };
  const slow = pending();
  const approval = pending();
  const late = pending();
  const saving = pending();
  const settings = { schemaVersion: 1, qualifiedId: plugin.qualifiedId, revision: 1, values: { text: "A draft" } };
  let lateSignal: AbortSignal | null | undefined;
  let approvedDigest: string | undefined;
  const calls: string[] = [];
  const count = (path: string) => calls.filter((value) => value === path).length;
  const fail = () => Response.json({ error: "synthetic" }, { status: 502 });
  const has = (text: string) => document.body.innerText.includes(text);
  const button = (label: string) => [...document.querySelectorAll("button")]
    .find((node) => node.innerText.trim() === label && !node.disabled);
  const toggle = () => document.querySelector<HTMLElement>('.capability-card [role="switch"]');
  const ready = () => toggle()?.matches(":enabled") ? toggle() : null;
  window.fetch = async (input, init) => {
    const [, id, , resource, ...rest] = new URL(String(input)).pathname.split("/");
    if (resource === "ai") calls.push([id, resource, ...rest].join("/"));
    if (resource !== "capability-plugins") return fallback(String(input).replace("/" + id + "/", "/"), init);
    const path = [id, ...rest].join("/");
    calls.push(path);
    if (path === "A/catalog" && count(path) === 1) return slow.response;
    if (path.endsWith("/approve")) {
      approvedDigest = JSON.parse(String(init?.body)).digest;
      return approval.response;
    }
    if (path.endsWith("/settings")) {
      if (init?.method === "PUT") return saving.response;
      return Response.json({
        packageDigest: plugin.versions[0].digest, settings,
        fields: [{ id: "text", payload: { type: "string" } }],
      });
    }
    if (path === "C") {
      lateSignal = init?.signal;
      return late.response;
    }
    if (path === "D/catalog/install") return Response.json({ package: { qualifiedId: "neuro.official/ocr", digest: "b".repeat(64) } });
    if (path === "D" && count(path) > 1) return fail();
    if (path.endsWith("/catalog")) {
      if (id === "D" || id === "E") return Response.json({ configured: true, packages: [{
        compatible: id === "D",
        entry: { qualifiedId: "neuro.official/ocr", name: "OCR", version: "1.0", publisher: { id: "neuro.official" },
          description: "Fixture", permissions: [],
          diskBytes: 1234, package: { bytes: 512 }, hostCompatibility: { loomCapabilityApi: { requiredFeatures: [], optionalFeatures: [] } } },
      }] });
      return Response.json({ configured: id === "B", packages: [] });
    }
    if (path.endsWith("/grants")) {
      if (id === "B" && count(path) === 1) return fail();
      return Response.json({ grants: [{ qualifiedId: plugin.qualifiedId, packageDigest: plugin.versions[0].digest,
        permissions: plugin.requestedPermissions }] });
    }
    return Response.json({ plugins: [{ ...plugin, name: "Reader " + id }], diskBytesByPlugin: {} });
  };
  try {
    setNativeDisplayVisible(false);
    render("A");
    await until(() => has("Reader A") && ready(), "slow catalog blocked installed plugin or grants");
    if (count("A/ai/routing") || count("A/ai/status")) throw Error("hidden panel polled AI models");
    setNativeDisplayVisible(true);
    await until(() => count("A/ai/routing") === 1 && count("A/ai/status") === 1, "AI reads did not resume once");
    slow.respond(fail());
    await until(() => has("Could not load the catalog") && button("Retry"), "missing catalog retry");
    if (!ready() || has("Pending")) throw Error("catalog failure affected installed grants");
    button("Retry")!.click();
    await until(() => has("Catalog Required"), "unconfigured catalog treated as failure");
    if (count("A") !== 1 || count("A/grants") !== 1 || count("A/catalog") !== 2) throw Error("retry was not scoped");
    ready()!.click();
    (await until(() => button("Cancel"), "permission review could not be cancelled")).click();
    await until(() => !document.querySelector('[role="dialog"]'), "permission review did not close");
    if (approvedDigest || calls.some((path) => path.endsWith("/enable"))) throw Error("cancel granted access");
    ready()!.click();
    (await until(() => button("Approve & Enable"), "review missing")).click();
    await until(() => calls.some((path) => path.endsWith("/approve")), "approval not sent");
    if (approvedDigest !== plugin.versions[0].digest) throw Error("approval lost its digest");
    render("B");
    await until(() => has("Reader B") && has("Permissions unknown") && button("Retry"), "missing unknown grant state");
    approval.respond(Response.json({}));
    if (ready() || has("Pending") || has("Reader A") || document.querySelector('[role="dialog"]')) throw Error("unsafe service switch");
    button("Retry")!.click();
    await until(ready, "grant retry did not unlock controls");
    if (!has("No OCR package") || count("B") !== 1 || count("B/catalog") !== 1) throw Error("catalog absence or grant retry incorrect");
    (await until(() => button("Settings"), "local settings unavailable")).click();
    (await until(() => button("Save"), "settings not editable")).click();
    await until(() => calls.filter((path) => path.endsWith("/settings")).length === 2, "save not sent");
    render("C");
    await until(() => count("C") === 1, "missing delayed plugin request");
    saving.respond(Response.json({ settings }));
    render("D");
    await until(() => has("Reader D") && button("Install"), "signed OCR action missing");
    if (!lateSignal?.aborted) throw Error("service switch did not abort the old request");
    if (has("Capability settings saved.") || document.querySelector('[role="dialog"]')) throw Error("late save escaped service session");
    late.respond(Response.json({ plugins: [{ ...plugin, name: "Reader C" }] }));
    button("Install")!.click();
    await until(() => has("Installed, but") && button("Retry"), "lost install outcome after failed refresh");
    if (count("D/catalog/install") !== 1 || button("Install") || has("Reader C") || !has("Reader D")) throw Error("stale installation state");
    render("E");
    await until(() => has("Incompatible"), "incompatible OCR not explained");
    if (button("Install") || calls.some((path) => path.endsWith("/enable"))) throw Error("unexpected install or late enable");
    render("E", false);
    await until(() => !has("Reader E"), "offline panel retained plugin state");
  } finally {
    setNativeDisplayVisible(true);
    window.fetch = fallback;
  }
}
