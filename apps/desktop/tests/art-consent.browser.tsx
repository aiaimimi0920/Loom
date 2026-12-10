import { createRoot } from "react-dom/client";
import { ArtOtterConsent } from "../src/components/art/ArtOtterConsent";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { setLanguage, uiText } from "../src/i18n";
import type { LocalArtConsentPreview } from "../src/services/loomApi/localArtConsent";

setLanguage("en");
const network = window.fetch.bind(window);
const scope: LocalArtConsentPreview = {
  revision: 0,
  artId: "test.publisher/fixture",
  artVersion: "1.2.3",
  packageDigest: "a".repeat(64),
  approvalDurationMs: 86_400_000,
  supportsPermanentApproval: true,
  permissions: ["preview"],
  services: [],
  approvals: [],
};
const device = { id: "otter-test", name: "Test Otter", enabled: true, approval: "approved", publicKey: "fixture-key" };
const decisions: string[] = [];

window.fetch = async (input, init) => {
  const path = new URL(String(input), location.origin).pathname;
  if (path === "/v1/devices") return Response.json({ devices: [device] });
  if (path === "/v1/art/local/approvals/preview") return Response.json(scope);
  if (path === "/v1/art/local/approvals/change") {
    const body = JSON.parse(String(init?.body));
    if (body.artId !== scope.artId || body.artVersion !== scope.artVersion ||
        body.packageDigest !== scope.packageDigest || body.deviceId !== device.id ||
        body.expectedDevicePublicKey !== device.publicKey || body.expectedRevision !== scope.revision) {
      throw Error("Consent lost its exact package, device or revision binding");
    }
    decisions.push(body.decision);
    scope.approvals = body.decision === "revoke" ? [] : [{
      deviceId: device.id,
      devicePublicKey: device.publicKey,
      validUntilMs: body.decision === "allow_until_revoked" ? 9_007_199_254_740_991 : Date.now() + scope.approvalDurationMs,
      offlineTtlMs: 0,
      permissions: scope.permissions,
      services: scope.services,
    }];
    return Response.json({ revision: ++scope.revision });
  }
  throw Error(`Unexpected daemon request: ${path}`);
};

function check(condition: unknown, reason: string): asserts condition {
  if (!condition) throw Error(reason);
}

async function until(check: () => boolean, reason: string) {
  const deadline = performance.now() + 4000;
  while (!check()) {
    if (performance.now() > deadline) throw Error(reason);
    await new Promise(resolve => setTimeout(resolve, 16));
  }
}

function select(label: "art.consent.device" | "art.consent.duration") {
  return document.querySelector<HTMLSelectElement>(`select[aria-label="${uiText(label)}"]`);
}

function choose(element: HTMLSelectElement | null, value: string) {
  check(element, `No selector for ${value}`);
  element.value = value;
  element.dispatchEvent(new Event("change", { bubbles: true }));
}

function button(label: "allow" | "alreadyPermanent" | "changeDuration" | "revoke") {
  return [...document.querySelectorAll<HTMLButtonElement>("button")]
    .find(item => item.textContent?.trim() === uiText(`art.consent.${label}`));
}

function click(label: "allow" | "changeDuration" | "revoke") {
  const action = button(label);
  check(action && !action.disabled, `Unavailable consent action: ${label}`);
  action.click();
}

async function run() {
  const root = createRoot(document.getElementById("root")!);
  const render = (key: string) => root.render(<LoomUiProvider>
    <ArtOtterConsent key={key} artId={scope.artId} baseUrl={location.origin} disabled={false} />
  </LoomUiProvider>);
  const open = async () => {
    await until(() => !!select("art.consent.device"), "Paired device selector did not load");
    document.querySelector<HTMLElement>("summary")!.click();
    choose(select("art.consent.device"), device.id);
  };
  const duration = () => select("art.consent.duration")?.value;
  const statuses = () => [...document.querySelectorAll("[role=status]")].map(item => item.textContent);

  render("current");
  await open();
  await until(() => duration() === "temporary", "Consent did not default to 24 hours");
  check(select("art.consent.duration")?.options[0].textContent === "24 hours", "Wrong default duration label");
  choose(select("art.consent.duration"), "permanent");
  await until(() => duration() === "permanent", "Permanent duration could not be selected");
  check(decisions.length === 0, "Selecting a duration should not grant permission");
  click("allow");
  await until(() => statuses().includes(uiText("art.consent.allowedPermanently")), "Permanent consent was not shown");
  check(duration() === "permanent" && button("alreadyPermanent")?.disabled, "Permanent consent offered a redundant renewal");
  choose(select("art.consent.duration"), "temporary");
  await until(() => !!button("changeDuration"), "Duration could not be changed after approval");
  click("changeDuration");
  await until(() => statuses().some(status => status?.startsWith("This version is allowed until ")),
    "Timed consent was not shown after shortening");
  click("revoke");
  await until(() => statuses().includes(uiText("art.consent.notAllowed")), "Revocation did not remove consent");
  check(!button("revoke") && decisions.join(",") === "allow_until_revoked,allow,revoke", "Unexpected consent decisions");

  delete scope.supportsPermanentApproval;
  render("legacy");
  await until(() => select("art.consent.device")?.value === "", "Legacy consent did not reload");
  await open();
  await until(() => statuses().includes(uiText("art.consent.notAllowed")), "Legacy consent did not select the paired device");
  check(!select("art.consent.duration") && button("allow")?.disabled === false, "Old daemon did not retain the timed action");
}

function finish(result: string) { void network("/result", { method: "POST", body: result }); }
run().then(() => finish("PASS"), error => finish(String(error)));
