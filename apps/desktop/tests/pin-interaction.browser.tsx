import { createRoot } from "react-dom/client";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { OtterPinInteraction } from "../src/components/settings/OtterPinInteraction";
import { setNativeDisplayVisible } from "../src/services/displayPolling";
import "../src/styles.css";
import "@neuro/ui/styles.css";

const actions = ["minify", "copy-and-close", "close", "toggle-actual-size", "none"] as const;
type Action = typeof actions[number];
const view = {
  online: true, receiverGeneration: "2".repeat(32), revision: 3,
  policy: { doubleClickAction: "minify" as Action, forceRedaction: false }, supportedDoubleClickActions: actions,
  pendingRequestId: null as string | null,
  lastReceipt: null as { requestId: string; status: string; code: string; appliedRevision: number } | null,
};
const writes: { expectedRevision: number; policy: typeof view.policy }[] = [];
let failReads = false;
let legacyRead = false;
let reads = 0;
const network = window.fetch.bind(window);
const requireThat = (ok: boolean, message: string) => {
  if (!ok) throw new Error(message);
};
window.fetch = async (input, init) => {
  const url = String(input);
  const route = url.match(/^\/c\/api\/v1\/otter\/devices\/(online|offline)\/pin-interaction(?:\?receiverGeneration=([0-9a-f]{32}))?$/);
  if (!route) return network(input, init);
  if (route[1] === "offline") {
    requireThat(init?.method !== "PUT", "sent a write to an offline device");
    ++reads;
    return Response.json({ ...view, online: false, receiverGeneration: null });
  }
  if (init?.method !== "PUT") {
    ++reads;
    if (legacyRead) return Response.json({ ...view, policy: { doubleClickAction: "minify" } });
    return failReads ? Response.json({}, { status: 503 }) : Response.json(view);
  }
  requireThat(route[2] === view.receiverGeneration, "write used the wrong receiver generation");
  const body = JSON.parse(String(init.body));
  requireThat(body.expectedRevision === view.revision && !view.pendingRequestId, "write was stale or overlapped");
  requireThat(body.policy.forceRedaction === view.policy.forceRedaction, "write changed the device privacy policy");
  writes.push(body);
  view.pendingRequestId = `pin-${writes.length}`;
  return Response.json(view, { status: 202 });
};

async function until(check: () => boolean, message: string) {
  const deadline = performance.now() + 4_000;
  while (!check()) {
    requireThat(performance.now() < deadline, message);
    await new Promise(resolve => setTimeout(resolve, 16));
  }
}
const card = () => document.querySelector<HTMLElement>('[data-setting-id="otter-pin-interaction"]');
const select = () => card()?.querySelector<HTMLSelectElement>("select");
function checkSingleRow() {
  requireThat(!document.querySelector('[data-setting-id="otter-force-redaction"]')
    && document.querySelectorAll(".settings-network-row").length === 1
    && card()?.querySelectorAll("select").length === 1 && !card()?.querySelector("input, .n-badge, header"),
    "the interaction was not reduced to one dropdown row");
}
const disabled = () => select()?.matches(":disabled") === true;
const hint = () => document.getElementById(select()?.getAttribute("aria-describedby") ?? "");

function choose(action: Action) {
  const control = select()!;
  requireThat(!control.disabled, "disabled control cannot send a change");
  control.value = action;
  control.dispatchEvent(new Event("change", { bubbles: true }));
}

function checkLayout(width: number) {
  const row = card()!;
  row.closest<HTMLElement>(".settings-workspace")!.style.width = `${width}px`;
  const bounds = row.getBoundingClientRect();
  const control = select()!.getBoundingClientRect();
  requireThat(bounds.width <= width && control.left >= bounds.left && control.right <= bounds.right
    && row.scrollWidth <= row.clientWidth + 1, `interaction row overflowed at ${width}px`);
  requireThat(getComputedStyle(row).display === "grid" && select()!.classList.contains("n-input"),
    "interaction did not reuse the standard settings row and selector");
}

async function run() {
  const root = createRoot(document.getElementById("root")!);
  const target = (id: string | null) => root.render(<LoomUiProvider>
    <div className="settings-workspace"><div className="settings-workspace__content">
      <OtterPinInteraction key={id ?? "all"} baseUrl="/c" online deviceId={id} />
    </div></div>
  </LoomUiProvider>);
  target("offline");
  await until(() => reads === 1 && disabled(), "offline receiver allowed changes");
  checkSingleRow();
  legacyRead = true;
  target("online");
  await until(() => !!card()?.querySelector('[role="alert"]') && disabled(),
    "a missing privacy choice was accepted as an editable policy");
  legacyRead = false;
  await until(() => select()?.value === "minify" && !disabled(), "online Otter did not expose the applied action");
  checkSingleRow();
  requireThat([...select()!.options].map(option => option.value).join(",") === actions.join(","),
    "wrong action set");
  requireThat(select()!.labels?.[0]?.textContent === "Double-click a pin"
    && hint()?.textContent?.includes("100 × 100") === true,
    "the selector lost its gesture label or applied effect hint");
  requireThat(!card()?.querySelector('[role="status"]'), "healthy state added a permanent status banner");
  checkLayout(720);
  checkLayout(300);
  select()!.focus();
  requireThat(document.activeElement === select() && select()!.matches(":focus-visible")
    && parseFloat(getComputedStyle(select()!).outlineWidth) >= 2,
    "selector keyboard focus ring was not visible");
  document.documentElement.dataset.loomTheme = "light";
  await until(() => !!card()?.closest('.neuro-root[data-neuro-mode="light"]'), "light theme did not reach the selector");
  checkLayout(300);
  choose("copy-and-close");
  await until(() => writes.length === 1 && disabled(), "action did not enter pending state");
  requireThat(select()?.value === "minify" && hint()?.getAttribute("role") === "status"
    && writes[0].policy.doubleClickAction === "copy-and-close" && writes[0].policy.forceRedaction === false,
    "pending write was shown as applied, or submitted the wrong action");
  const requestId = view.pendingRequestId!;
  failReads = true;
  await until(() => !!card()?.querySelector('[role="alert"]'), "read failure did not report feedback");
  failReads = false;
  setNativeDisplayVisible(false);
  const hiddenReads = reads;
  view.pendingRequestId = null;
  view.revision = 4;
  view.policy = writes[0].policy;
  view.lastReceipt = { requestId, status: "applied", code: "ok", appliedRevision: 4 };
  await new Promise(resolve => setTimeout(resolve, 1100));
  requireThat(reads === hiddenReads && disabled(), "hidden settings polled or accepted a stale receipt");
  setNativeDisplayVisible(true);
  await until(() => select()?.value === "copy-and-close" && !disabled(), "applied receipt never reconciled");
  requireThat(reads === hiddenReads + 1, "restoration replayed missed pin reads");
  requireThat(hint()?.textContent?.includes("annotated image") === true && !card()?.querySelector('[role="status"]'),
    "applied action did not restore its concise effect hint");
  choose("close");
  await until(() => writes.length === 2 && disabled(), "second action did not use the refreshed revision");
  requireThat(select()?.value === "copy-and-close" && writes[1].policy.forceRedaction === false
    && writes[1].policy.doubleClickAction === "close" && writes[1].expectedRevision === 4,
    "pending action was shown as applied or changed privacy");
  view.lastReceipt = { requestId: view.pendingRequestId!, status: "applied", code: "ok", appliedRevision: 5 };
  view.pendingRequestId = null;
  view.revision = 5;
  view.policy = writes[1].policy;
  await until(() => select()?.value === "close" && !disabled(), "second action did not apply");
  // The paired device changes both fields independently of the Loom control.
  view.policy = { doubleClickAction: "copy-and-close", forceRedaction: true };
  view.revision = 6;
  view.lastReceipt = null;
  await until(() => select()?.value === "copy-and-close" && !disabled(), "device update never appeared");
  checkSingleRow();
  choose("none");
  await until(() => writes.length === 3 && disabled(), "third request did not use the refreshed revision");
  requireThat(writes[2].policy.forceRedaction === true && writes[2].expectedRevision === 6
    && writes[2].policy.doubleClickAction === "none",
    "changing double-click would silently disable privacy");
  view.lastReceipt = { requestId: view.pendingRequestId!, status: "expired", code: "request_expired", appliedRevision: 0 };
  view.pendingRequestId = null;
  await until(() => !!card()?.querySelector('[role="alert"]') && !disabled(), "expiry never settled");
  requireThat(select()?.value === "copy-and-close", "expired action replaced the applied value");
  choose("toggle-actual-size");
  await until(() => writes.length === 4 && disabled(), "action after expiry did not enter pending state");
  requireThat(writes[3].policy.forceRedaction === true && writes[3].expectedRevision === 6
    && writes[3].policy.doubleClickAction === "toggle-actual-size", "expiry reset the device privacy policy");
  view.lastReceipt = { requestId: view.pendingRequestId!, status: "applied", code: "ok", appliedRevision: 7 };
  view.pendingRequestId = null;
  view.revision = 7;
  view.policy = writes[3].policy;
  await until(() => select()?.value === "toggle-actual-size" && !disabled(), "final action was not reflected");
  target(null);
  await until(disabled, "All enabled a device-only action");
  requireThat(card()?.textContent?.includes("device selector above") === true, "All did not explain how to choose a device");
  checkSingleRow();
  requireThat(writes.length === 4, "All unexpectedly sent a change");
  root.unmount();
}

void run().then(
  () => network("/result", { method: "POST", body: "PASS" }),
  (error: unknown) => network("/result", { method: "POST", body: String(error) }),
);
