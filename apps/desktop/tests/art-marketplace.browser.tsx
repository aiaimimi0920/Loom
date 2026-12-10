import "@neuro/ui/styles.css";
import "../src/styles/foundation.css";
import { createRoot } from "react-dom/client";
import { ArtStoreCard } from "../src/components/art/ArtMarketplace";
import { AppToastViewport } from "../src/components/feedback/AppFeedback";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { setLanguage, uiText } from "../src/i18n";

setLanguage("en");
const network = window.fetch.bind(window);
const makeRow = (id: string, title: string, publisherId: string, sha256: string) => ({
  id, title, sha256, label: "1.0.0", kind: "art", size: 1024, policy: "loom-art-zip-format-v1",
  loomPackage: {
    packageId: "image-ab-compare", qualifiedId: `${publisherId}/image-ab-compare`,
    name: title, version: "1.0.0", description: "", publisherId, publisherName: publisherId,
    framework: "process", transport: null, tools: [], signed: true,
  },
});
const unreviewed = makeRow("unreviewed", "Unreviewed comparison", "neuro.official", "a".repeat(64));
const approved = { ...makeRow("approved", "Official comparison", "neuro.official", "b".repeat(64)), official: true };
const other = makeRow("other", "Other publisher comparison", "publisher.test", "c".repeat(64));
const installedTools = [{
  id: "image-ab-compare",
  name: other.title,
  metadata: { artPackage: { qualifiedId: other.loomPackage.qualifiedId } },
}];
const payloads: unknown[] = [];
let refreshes = 0;
let failInstallation = false;
window.fetch = async (input, init) => {
  const path = new URL(String(input), location.origin).pathname;
  if (path === "/v1/asset-library/catalog") {
    return Response.json({ items: [unreviewed, approved, other], nextAfter: null });
  }
  if (path === "/v1/asset-library/install") {
    payloads.push(JSON.parse(String(init?.body)));
    if (failInstallation) return Response.json({ code: "fixture_install_failed" }, { status: 400 });
    return Response.json({
      download: { publicationId: approved.id, path: "test.zip", size: approved.size, sha256: approved.sha256 },
      installation: {},
    });
  }
  throw Error(`Unexpected daemon request: ${path}`);
};

function card(title: string) {
  return [...document.querySelectorAll(".art-market-entry")].find((item) => item.querySelector("h3")?.textContent === title);
}

async function until(check: () => boolean, message: string) {
  const deadline = performance.now() + 4000;
  while (!check()) {
    if (performance.now() > deadline) throw Error(message);
    await new Promise(resolve => setTimeout(resolve, 16));
  }
}

async function run() {
  const root = createRoot(document.getElementById("root")!);
  const render = (officialOnly: boolean) => root.render(<LoomUiProvider>
    <ArtStoreCard baseUrl={location.origin} active frameworks={[]} installedTools={installedTools}
      selectedFrameworkIds={null} searchText="" officialOnly={officialOnly} refreshToken={0}
      onInstalled={() => { ++refreshes; }} />
    <AppToastViewport />
  </LoomUiProvider>);
  render(false);
  await until(() => document.querySelectorAll(".art-market-entry").length === 3, "Catalog rows did not load");
  if (!card(unreviewed.title) || !card(approved.title) || !card(other.title)) {
    throw Error("Different publications with the same Art identity were merged");
  }
  if (!card(other.title)?.textContent?.includes(uiText("mcp.health.installed")) ||
      !card(approved.title)?.querySelector("button")) {
    throw Error("Installed status ignored the Art publisher");
  }
  render(true);
  await until(() => !!card(approved.title) && document.querySelectorAll(".art-market-entry").length === 1,
    "Official-only filter did not preserve the approved publication");
  const install = card(approved.title)?.querySelector("button");
  if (install?.disabled !== false) throw Error("Official install button is unavailable");
  install.click();
  await until(() => refreshes === 1, "Official Art did not install with one click");
  const expected = [{ publicationId: approved.id, kind: "art", sha256: approved.sha256 }];
  if (JSON.stringify(payloads) !== JSON.stringify(expected)) throw Error("Wrong publication or ZIP digest selected");
  const toastSelector = ".n-toast-stack .n-toast.n-tone-success";
  await until(() => !!document.querySelector(toastSelector), "Installation success did not appear in the global Toast");
  const toast = document.querySelector<HTMLButtonElement>(toastSelector)!;
  const stack = toast.parentElement!;
  const { top, right } = stack.getBoundingClientRect();
  if (getComputedStyle(stack).position !== "fixed" || top !== 58 || window.innerWidth - right !== 16) {
    throw Error(`Toast is not anchored in the upper-right below the title bar: ${top}, ${right}`);
  }
  if (!toast.textContent?.includes(approved.title) || document.querySelector(".art-store__message")) {
    throw Error("Success must name the installed Art and not render an inline banner");
  }
  toast.click();
  await until(() => !document.querySelector(toastSelector), "Success Toast could not be dismissed");

  failInstallation = true;
  install.click();
  await until(() => !!document.querySelector(".art-store__message[role=alert] button"), "Installation error lost its inline retry");
  if (refreshes !== 1 || document.querySelector(toastSelector)) throw Error("Failed install reported success");
}

function finish(result: string) { void network("/result", { method: "POST", body: result }); }
run().then(() => finish("PASS"), error => finish(String(error)));
