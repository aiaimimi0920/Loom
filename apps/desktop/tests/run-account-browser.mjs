// Headless Chromium gates, using synthetic responses or a disposable loopback daemon.
import { execFile } from "node:child_process";
import { createServer } from "node:http";
import { access, mkdir, mkdtemp, readFile, realpath, rm } from "node:fs/promises";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { createRsbuild } from "@rsbuild/core";
import { pluginReact } from "@rsbuild/plugin-react";
import { startSettingsDaemon } from "./managed-settings-daemon.mjs";

const desktop = await realpath(fileURLToPath(new URL("..", import.meta.url)));
const suite = process.argv[2] ?? "account";
const entry = new Map([
  ["account", "./tests/account-session.browser.tsx"],
  ["canvas", "./tests/canvas-ownership.browser.tsx"],
  ["settings", "./tests/settings-persistence.browser.tsx"],
  ["pin-interaction", "./tests/pin-interaction.browser.tsx"],
  ["managed-settings", "./tests/managed-settings.browser.tsx"],
  ["frameworks", "./tests/framework-install.browser.tsx"],
  ["art-marketplace", "./tests/art-marketplace.browser.tsx"],
  ["art-consent", "./tests/art-consent.browser.tsx"],
  ["ai-models", "./tests/ai-models.browser.tsx"],
  ["virtual-screens", "./tests/virtual-screens.browser.tsx"],
]).get(suite);
if (!entry) throw new Error("Expected browser suite: account, canvas, settings, pin-interaction, managed-settings, frameworks, art-marketplace, art-consent, ai-models or virtual-screens");
const candidates = [process.env.CHROME_BIN, process.env.ProgramFiles && join(process.env.ProgramFiles, "Google/Chrome/Application/chrome.exe"),
  process.env["ProgramFiles(x86)"] && join(process.env["ProgramFiles(x86)"], "Microsoft/Edge/Application/msedge.exe")].filter(Boolean);
let executable;
for (const path of candidates) { try { await access(path); executable = path; break; } catch {} }
if (!executable) throw new Error("Set CHROME_BIN to an installed Chromium executable");
const tmpRoot = resolve(desktop, `../../.tmp/${suite}-browser`);
await mkdir(tmpRoot, { recursive: true });
if (await realpath(tmpRoot) !== tmpRoot) throw new Error("Browser stage is outside the expected repository path");
const stage = await mkdtemp(join(tmpRoot, "run-"));
const out = join(stage, "web");
let browser, server, timer, daemon;
try {
  const builder = await createRsbuild({ cwd: desktop, rsbuildConfig: {
    plugins: [pluginReact()], source: { entry: { index: entry } },
    html: { mountId: "root" }, output: { cleanDistPath: false, distPath: { root: out } },
  } });
  await builder.build();
  if (suite === "managed-settings") daemon = await startSettingsDaemon(desktop, stage);
  let resolveResult, rejectResult;
  const result = { promise: new Promise((yes, no) => { resolveResult = yes; rejectResult = no; }), resolve: (v) => resolveResult(v), reject: (e) => rejectResult(e) };
  server = createServer(async (req, res) => {
    try {
      if (req.url === "/result" && req.method === "POST") {
        let text = "";
        for await (const chunk of req) { text += chunk; if (text.length > 1024) throw Error("Oversized result"); }
        res.writeHead(204).end(); result.resolve(text); return;
      }
      if (daemon && await daemon.route(req, res)) return;
      const path = resolve(out, "." + (req.url === "/" ? "/index.html" : new URL(req.url, "http://localhost").pathname));
      if (!path.startsWith(out + sep)) { res.writeHead(404).end(); return; }
      const bytes = await readFile(path);
      res.setHeader("Content-Type", path.endsWith(".js") ? "application/javascript" : path.endsWith(".css") ? "text/css" : "text/html");
      res.end(bytes);
    } catch { res.writeHead(404).end(); }
  });
  await new Promise((yes, no) => server.once("error", no).listen(0, "127.0.0.1", yes));
  timer = setTimeout(() => result.reject(Error(`${suite} browser test timed out`)), 30000);
  browser = execFile(executable, ["--headless", "--no-first-run", "--disable-background-networking",
    "--disable-extensions", `--user-data-dir=${join(stage, "profile")}`, `http://127.0.0.1:${server.address().port}/`], { windowsHide: true });
  browser.once("error", result.reject);
  browser.once("exit", (code) => result.reject(Error(`Browser exited before reporting: ${code}`)));
  const outcome = await result.promise;
  if (outcome !== "PASS") throw Error(outcome);
  console.log(`${suite} browser regression passed (${daemon ? "isolated Rust daemon" : "synthetic daemon responses"}).`);
} finally {
  clearTimeout(timer);
  if (browser && browser.exitCode === null && browser.signalCode === null) {
    const closed = new Promise(resolve => browser.once("close", resolve));
    browser.kill(); await closed;
  }
  server?.closeAllConnections();
  if (server?.listening) await new Promise(resolve => server.close(resolve));
  if (daemon) await daemon.close();
  if (dirname(await realpath(stage)) === await realpath(tmpRoot) && relative(tmpRoot, stage).startsWith("run-")) {
    await rm(stage, { recursive: true, force: true, maxRetries: 6, retryDelay: 200 });
  }
}
