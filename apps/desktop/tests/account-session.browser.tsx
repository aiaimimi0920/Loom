import { StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";
import { AccountWorkspacePanel } from "../src/components/account/AccountWorkspacePanel";
import { useUnifiedAccountSession } from "../src/components/account/useUnifiedAccountSession";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { setLanguage } from "../src/i18n/index";

// Two synthetic daemon sessions, in one real React tree (no navigation/remount by the fixture).
setLanguage("en");
const network = window.fetch.bind(window);
const signedOut = { status: "signed_out", configured: true };
const account = (name: string) => ({ status: "signed_in", principal: `user-${name}`, name });
const entry = { id: "fixture", source: "cloud", platform: "custom", platformName: "Example",
  label: "Fixture vault", accountHint: "", authMode: "password", aiPolicy: "deny", endpointUrl: "" };
let loggedOut = false;
let failB = true;
let releaseReveal: (() => void) | undefined;
let releaseStatus: (() => void) | undefined;
let reveals = 0;
const secret = "synthetic-only-secret";
const json = (body: unknown, status = 200) => Response.json(body, { status });
window.fetch = async (input, init) => {
  const path = String(input);
  if (!path.includes("/v1/")) return network(input, init);
  const isB = path.startsWith("/daemon-b/");
  if (isB && failB && path.endsWith("/status")) {
    await new Promise<void>((resolve) => { releaseStatus = resolve; });
    return json({}, 500);
  }
  if (path.endsWith("/logout")) { loggedOut = true; return json(signedOut); }
  if (path.endsWith("/status") || path.endsWith("/refresh")) {
    return json(loggedOut && !isB ? signedOut : account(isB ? "Bob" : "Alice"));
  }
  if (path.endsWith("/list")) return json({ accounts: loggedOut && !isB ? [] : [entry], cloudSignedIn: !loggedOut || isB });
  if (path.endsWith("/reveal")) {
    if (++reveals === 1) await new Promise<void>((resolve) => { releaseReveal = resolve; });
    return json({ account: entry, secrets: { password: secret } });
  }
  throw new Error(`Unexpected fixture request: ${path}`);
};

function Fixture() {
  const [baseUrl, setBaseUrl] = useState("/daemon-a");
  const session = useUnifiedAccountSession(baseUrl, true);
  return <><button id="switch" onClick={() => setBaseUrl("/daemon-b")}>Switch daemon</button>
    <button id="refresh" onClick={() => void session.refreshSession()}>Refresh</button>
    <output id="session-error">{session.error}</output>
    <AccountWorkspacePanel baseUrl={baseUrl} online session={session}/></>;
}
const tick = () => new Promise((resolve) => setTimeout(resolve, 16));
async function until(check: () => boolean, message: string) {
  const end = performance.now() + 5000;
  while (!check()) { if (performance.now() > end) throw new Error(message); await tick(); }
}
const button = (text: string) => Array.from(document.querySelectorAll("button")).find(b => b.textContent?.trim() === text && !b.disabled);
const visible = (text: string) => document.body.innerText.includes(text);
const fields = () => Array.from(document.querySelectorAll("input")).map(i => i.value);
const requireThat = (ok: boolean, message: string) => { if (!ok) throw new Error(message); };

async function run() {
  createRoot(document.getElementById("root")!).render(<StrictMode><LoomUiProvider><Fixture/></LoomUiProvider></StrictMode>);
  await until(() => visible("Alice") && !!button("Edit"), "A did not load");
  button("Edit")!.click();
  await until(() => !!releaseReveal, "A reveal did not start");
  button("Sign out")!.click();
  await until(() => !visible("Alice") && !visible(entry.label), "sign-out retained the old account");
  releaseReveal!();
  await tick(); await tick();
  requireThat(!document.querySelector('[role="dialog"]') && !fields().includes(secret), "late reveal opened the signed-out vault");

  loggedOut = false;
  document.getElementById("refresh")!.click();
  await until(() => visible("Alice") && !!button("Edit"), "A refresh did not restore the test session");
  document.getElementById("switch")!.click();
  await until(() => !!releaseStatus, "B status did not start");
  requireThat(!visible("Alice") && !button("Sign out"), "B displayed A while its status was unknown");
  releaseStatus!();
  await until(() => !!document.getElementById("session-error")!.textContent, "B error not surfaced");
  requireThat(!visible("Alice") && !visible(entry.label), "B status failure disclosed A's identity or cloud list");
  failB = false;
  document.getElementById("refresh")!.click();
  await until(() => visible("Bob") && !!button("Edit"), "B did not recover");
  button("Edit")!.click();
  await until(() => !!document.querySelector('[role="dialog"]') && fields().includes(secret), "current B reveal must still work");
  document.getElementById("refresh")!.click();
  await tick(); await tick();
  requireThat(fields().includes(secret), "same-principal refresh discarded the editor");
}
run().then(() => finish("PASS"), e => finish(String(e)));
function finish(result: string) {
  void network("/result", { method: "POST", body: result });
}
