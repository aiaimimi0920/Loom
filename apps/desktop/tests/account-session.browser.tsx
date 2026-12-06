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
const account = (principal: string, name: string) => ({ status: "signed_in", principal, name });
const vault = (owner: string) => ({
  entry: { id: `vault-${owner}`, source: "cloud", platform: "custom", platformName: "Example",
    label: `Vault ${owner}`, accountHint: "", authMode: "password", aiPolicy: "deny", endpointUrl: "" },
  secret: `synthetic-secret-${owner}`,
});
const a = vault("A"), b = vault("B");
let loggedOut = false;
let failB = true;
let bobName = "Bob";
let releaseReveal: (() => void) | undefined;
let releaseStatus: (() => void) | undefined;
const reveals: { path: string; method?: string; id: string; source: string }[] = [];
const json = (body: unknown, status = 200) => Response.json(body, { status });
window.fetch = async (input, init) => {
  const path = String(input);
  if (!path.includes("/v1/")) return network(input, init);
  const isB = path.startsWith("/daemon-b/");
  const base = isB ? "/daemon-b" : "/daemon-a";
  const { entry, secret } = isB ? b : a;
  if (isB && failB && path === `${base}/v1/naccount/status`) {
    await new Promise<void>((resolve) => { releaseStatus = resolve; });
    return json({}, 500);
  }
  if (path === "/daemon-a/v1/naccount/logout") { loggedOut = true; return json(signedOut); }
  if (path === `${base}/v1/naccount/status` || path === `${base}/v1/naccount/refresh`) {
    return json(loggedOut && !isB ? signedOut : isB ? account("bob", bobName) : account("alice", "Alice"));
  }
  if (path === `${base}/v1/hosted-accounts/list`) return json({ accounts: loggedOut && !isB ? [] : [entry], cloudSignedIn: !loggedOut || isB });
  if (path === `${base}/v1/hosted-accounts/reveal`) {
    const { id, source } = JSON.parse(String(init?.body));
    reveals.push({ path, method: init?.method, id, source });
    if (!isB) await new Promise<void>((resolve) => { releaseReveal = resolve; });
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
  await until(() => visible("Alice") && visible(a.entry.label) && !!button("Edit"), "A did not load");
  button("Edit")!.click();
  await until(() => !!releaseReveal, "A reveal did not start");
  button("Sign out")!.click();
  await until(() => !visible("Alice") && !visible(a.entry.label), "sign-out retained the old account");
  releaseReveal!();
  await tick(); await tick();
  requireThat(!document.querySelector('[role="dialog"]') && !fields().includes(a.secret), "late reveal opened the signed-out vault");

  loggedOut = false;
  document.getElementById("refresh")!.click();
  await until(() => visible("Alice") && !!button("Edit"), "A refresh did not restore the test session");
  document.getElementById("switch")!.click();
  await until(() => !!releaseStatus, "B status did not start");
  requireThat(!visible("Alice") && !visible(a.entry.label) && !button("Sign out"), "B displayed A while its status was unknown");
  releaseStatus!();
  await until(() => !!document.getElementById("session-error")!.textContent, "B error not surfaced");
  requireThat(!visible("Alice") && !visible(a.entry.label), "B status failure disclosed A's identity or cloud list");
  failB = false;
  document.getElementById("refresh")!.click();
  await until(() => visible("Bob") && visible(b.entry.label) && !!button("Edit"), "B did not recover");
  button("Edit")!.click();
  await until(() => !!document.querySelector('[role="dialog"]') && fields().includes(b.secret), "current B reveal must still work");
  requireThat(!visible(a.entry.label) && !fields().includes(a.secret), "B rendered A's vault data");
  requireThat(reveals.length === 2 && reveals.every(({ path, method, id, source }, index) =>
    path === `/daemon-${index === 0 ? "a" : "b"}/v1/hosted-accounts/reveal` && method === "POST"
    && id === [a, b][index].entry.id && source === "cloud"), "reveals did not address the owning daemon and account");
  bobName = "Bobby refreshed";
  document.getElementById("refresh")!.click();
  await until(() => visible(bobName), "same-principal refresh did not complete");
  requireThat(fields().includes(b.secret), "same-principal refresh discarded the editor");
}
run().then(() => finish("PASS"), e => finish(String(e)));
function finish(result: string) {
  void network("/result", { method: "POST", body: result });
}
