import { readSettingsDocument } from "../src/services/loomApi/settingsDocument";

// The iframe HTML, inline script, validation, CAS response and persisted data all come from Rust.
async function page(app: string) {
  const frame = document.createElement("iframe");
  const loaded = new Promise(resolve => frame.addEventListener("load", resolve, { once: true }));
  frame.src = `/settings/${app}`;
  document.body.append(frame);
  await loaded;
  const doc = frame.contentDocument!;
  const form = doc.querySelector("form")!;
  const message = doc.querySelector("#message")!;
  const revision = () => Number((form.elements.namedItem("expected_revision") as HTMLInputElement).value);
  const save = async () => {
    message.textContent = "";
    form.requestSubmit();
    const deadline = performance.now() + 4000;
    while (!message.textContent) {
      if (performance.now() > deadline) throw Error(`${app}: no response to Save`);
      await new Promise(resolve => setTimeout(resolve, 16));
    }
    return message.textContent;
  };
  return { form, win: frame.contentWindow!, revision, save,
    field: (name: string) => form.querySelector<HTMLInputElement>(`[data-config-path="${name}"]`)! };
}
async function read(app: string) {
  const response = await fetch(`/v1/configuration/apps/${app}`);
  if (!response.ok) throw Error(`GET ${app}: ${response.status}`);
  return response.json();
}
function check(ok: boolean, reason: string) { if (!ok) throw Error(reason); }
function canonicalJson(value: unknown) {
  return JSON.stringify(value, (_key, item) => {
    if (item === null || typeof item !== "object" || Array.isArray(item)) return item;
    return Object.fromEntries(Object.keys(item).sort().map(key => [key, item[key]]));
  });
}
async function tea() {
  const first = await page("tea"), stale = await page("tea");
  const realFetch = first.win.fetch.bind(first.win);
  let release!: () => void, calls = 0;
  const held = new Promise<void>(resolve => { release = resolve; });
  first.win.fetch = async (...args) => { ++calls; await held; return realFetch(...args); };
  first.field("notifications_enabled").checked = false;
  const saving = first.save();
  first.form.requestSubmit();
  release();
  check(await saving === "Saved." && calls === 1, "duplicate submit was not coalesced");
  first.win.fetch = realFetch;
  first.field("human_ticket_default_approval_policy").value = "manual_only";
  const reply = await first.save();
  check(reply === "Saved." && first.revision() === 3, `Tea second save: ${reply}`);
  const conflict = await stale.save();
  check(conflict.includes("revision_conflict") && stale.revision() === 1, "stale Tea page overwrote the current document");
  const latest = await read("tea");
  check(latest.document.revision === 3 && latest.config.notifications_enabled === false
    && latest.config.human_ticket_default_approval_policy === "manual_only", "Tea changes were not preserved");

  // Inject transport/receipt failures only after the actual server-side CAS checks.
  first.win.fetch = async () => { throw Error("offline fixture"); };
  check((await first.save()).includes("offline fixture") && first.revision() === 3, "network failure advanced the revision");
  first.win.fetch = async () => Response.json({ ok: true, document: { revision: 99 }, config: latest.config });
  check(await first.save() !== "Saved." && first.revision() === 3, "invalid receipt advanced the revision");
}
async function voice(app: "hook" | "talk") {
  const initial = await read(app);
  const ui = await page(app);
  ui.field("trigger.toggle_shortcut").value = "Ctrl+Alt+9";
  const transcript = '语音 <fixture> & "quotes"';
  ui.field("provider.mock_transcript").value = transcript;
  const reply = await ui.save();
  check(reply === "Saved.", `${app} save: ${reply}`);
  const latest = await read(app);
  initial.config.trigger.toggle_shortcut = "Ctrl+Alt+9";
  initial.config.provider.mock_transcript = transcript;
  check(latest.document.revision === 2 && ui.revision() === 2
    && canonicalJson(latest.config) === canonicalJson(initial.config), `${app} save changed unrelated configuration`);
  const reopened = await page(app);
  check(reopened.field("provider.mock_transcript").value === transcript
    && reopened.field("provider.endpoint").value === "", `${app} did not round-trip text and null fields`);
}
async function desktopContract() {
  const response = await fetch("/v1/settings");
  check(response.ok && !!readSettingsDocument(await response.json()).general, "real daemon settings contract rejected");
}
const results = await Promise.allSettled([tea(), voice("hook"), voice("talk"), desktopContract()]);
const failures = results.flatMap(r => r.status === "rejected" ? [String(r.reason)] : []);
void fetch("/result", { method: "POST", body: failures.join("; ").slice(0, 1000) || "PASS" });
export {};
