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
  ["canvas-refresh", "./tests/canvas-refresh.browser.tsx"],
  ["canvas-viewport", "./tests/canvas-viewport.browser.tsx"],
  ["canvas-overview", "./tests/canvas-overview.browser.tsx"],
  ["canvas-nodes", "./tests/canvas-nodes.browser.tsx"],
  ["canvas-previews", "./tests/canvas-previews.browser.tsx"],
  ["canvas-rasters", "./tests/canvas-rasters.browser.tsx"],
  ["settings", "./tests/settings-persistence.browser.tsx"],
  ["orch-compute", "./tests/orch-compute.browser.tsx"],
  ["pin-interaction", "./tests/pin-interaction.browser.tsx"],
  ["managed-settings", "./tests/managed-settings.browser.tsx"],
  ["frameworks", "./tests/framework-install.browser.tsx"],
  ["art-marketplace", "./tests/art-marketplace.browser.tsx"],
  ["art-consent", "./tests/art-consent.browser.tsx"],
  ["ai-models", "./tests/ai-models.browser.tsx"],
  ["virtual-screens", "./tests/virtual-screens.browser.tsx"],
]).get(suite);
if (!entry) throw new Error("Expected browser suite: account, canvas, canvas-refresh, canvas-viewport, canvas-overview, canvas-nodes, canvas-previews, canvas-rasters, settings, orch-compute, pin-interaction, managed-settings, frameworks, art-marketplace, art-consent, ai-models or virtual-screens");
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
  if (suite === "canvas-refresh" && /^PASS (?:[0-9]+\.[0-9]{3} ){2}[0-9]+\.[0-9]{3}$/.test(outcome)) {
    console.log(`256 nodes, minimap on, median ms (clone / status / move): ${outcome.slice(5)}`);
  } else if (suite === "canvas-viewport" && /^PASS [0-9]+ (?:[0-9]+\.[0-9]{3} ){5}[0-9]+ [0-9]+(?: [0-9]+\.[0-9]{3}){16}$/.test(outcome)) {
    const values = outcome.slice(5).split(" ");
    console.log(`1024 nodes: scene elements / zoom median ms / pan median ms / pan p95 ms / move median ms (map off / on): ${values.slice(0, 6).join(" ")}`);
    console.log(`Minimap only (forced / incremental): projections ${values[6]} / ${values[7]}, median ms ${values[8]} / ${values[9]}`);
    console.log(`Overview with SVG, median rAF ms (clipped placeholder text / compact): ${values[10]} / ${values[11]}`);
    console.log(`Overview with all nodes selected, median zoom rAF / median commit / p95 rAF ms: ${values.slice(12, 15).join(" ")}`);
    console.log(`Switching 32-node components, median click-to-commit ms: ${values[15]}`);
    console.log(`Detail with SVG, median commit / through layout / rAF / p95 rAF ms: ${values.slice(16, 20).join(" ")}`);
    console.log(`Zoom across 50%, median commit / through layout / rAF / p95 rAF ms: ${values.slice(20).join(" ")}`);
  } else if (suite === "canvas-overview" && /^PASS (?:[0-9]+ ){3}(?:[0-9]+\.[0-9]{3} ){2}[0-9]+ [0-9]+\.[0-9]{3} [0-9]+(?: [0-9]+\.[0-9]{3}){3}$/.test(outcome)) {
    const values = outcome.slice(5).split(" ");
    console.log(`1024-node SVG zoom: paths / filtered paths / DOM writes / median commit ms / median rAF interval ms: ${values.slice(0, 5).join(" ")}`);
    console.log(`Cropped SVG zoom: wires at 2x / median commit ms: ${values.slice(5, 7).join(" ")}`);
    console.log(`Continuous SVG zoom: median path characters / median commit ms (grid / off-grid / selected grid): ${values.slice(7).join(" ")}`);
  } else if (suite === "canvas-nodes" && /^PASS [0-9]+ [0-9]+ (?:[0-9]+\.[0-9]{3} ){13}[0-9]+(?: [0-9]+\.[0-9]{3}){7}$/.test(outcome)) {
    const values = outcome.slice(5).split(" ");
    console.log(`1024 nodes: elements (fit / zoom), median mount ms: ${values.slice(0, 3).join(" ")}`);
    console.log(`Mount breakdown, median React commit / style and layout ms: ${values.slice(18, 20).join(" ")}`);
    console.log(`Snapshot refresh, median commit ms (metadata / last label / insert or remove): ${values.slice(20).join(" ")}`);
    for (const [i, label] of ["Fit (translucent border)", "Detail (eager layout)", "Pan (eager layout)"].entries()) {
      console.log(`${label}: median layout / rAF ms (forced, normal): ${values.slice(3 + i * 4, 7 + i * 4).join(" ")}`);
    }
    console.log(`Switching 32-node components, node layer only: peak highlight checks / median switch ms / median first selection ms: ${values.slice(15, 18).join(" ")}`);
  } else if (suite === "canvas-previews" && /^PASS (?:[0-9]+ ){3}[0-9]+\.[0-9]{3}$/.test(outcome)) {
    const [reads, bytes, visits, pan] = outcome.slice(5).split(" ");
    console.log(`1024 nodes, 8 alternating views of 32 PNGs: native reads / payload bytes: ${reads} ${bytes}`);
    console.log(`40 pans with unchanged previews: highlight checks / median commit ms: ${visits} ${pan}`);
  } else if (suite === "canvas-rasters" && /^PASS [0-9]+ [0-9]+ [0-9]+$/.test(outcome)) {
    console.log(`12 large PNGs: overview pixels / detail pixels / native reads: ${outcome.slice(5)}`);
  } else if (outcome !== "PASS") throw Error(outcome);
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
