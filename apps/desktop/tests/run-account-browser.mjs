// Headless Chromium gate for identity changes. All API replies are synthetic and local.
import { execFile } from "node:child_process";
import { createServer } from "node:http";
import { access, mkdir, mkdtemp, readFile, realpath, rm } from "node:fs/promises";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { createRsbuild } from "@rsbuild/core";
import { pluginReact } from "@rsbuild/plugin-react";

const desktop = await realpath(fileURLToPath(new URL("..", import.meta.url)));
const candidates = [process.env.CHROME_BIN, process.env.ProgramFiles && join(process.env.ProgramFiles, "Google/Chrome/Application/chrome.exe"),
  process.env["ProgramFiles(x86)"] && join(process.env["ProgramFiles(x86)"], "Microsoft/Edge/Application/msedge.exe")].filter(Boolean);
let executable;
for (const path of candidates) { try { await access(path); executable = path; break; } catch {} }
if (!executable) throw new Error("Set CHROME_BIN to an installed Chromium executable");
const tmpRoot = resolve(desktop, "../../.tmp/account-browser");
await mkdir(tmpRoot, { recursive: true });
const stage = await mkdtemp(join(tmpRoot, "run-"));
const out = join(stage, "web");
let browser, server, timer;
try {
  const builder = await createRsbuild({ cwd: desktop, rsbuildConfig: {
    plugins: [pluginReact()], source: { entry: { index: "./tests/account-session.browser.tsx" } },
    html: { mountId: "root" }, output: { cleanDistPath: false, distPath: { root: out } },
  } });
  await builder.build();
  const result = Promise.withResolvers();
  server = createServer(async (req, res) => {
    try {
      if (req.url === "/result" && req.method === "POST") {
        let text = "";
        for await (const chunk of req) { text += chunk; if (text.length > 1024) throw Error("Oversized result"); }
        res.writeHead(204).end(); result.resolve(text); return;
      }
      const path = resolve(out, "." + (req.url === "/" ? "/index.html" : new URL(req.url, "http://localhost").pathname));
      if (!path.startsWith(out + sep)) { res.writeHead(404).end(); return; }
      const bytes = await readFile(path);
      res.setHeader("Content-Type", path.endsWith(".js") ? "application/javascript" : path.endsWith(".css") ? "text/css" : "text/html");
      res.end(bytes);
    } catch { res.writeHead(404).end(); }
  });
  await new Promise((yes, no) => server.once("error", no).listen(0, "127.0.0.1", yes));
  timer = setTimeout(() => result.reject(Error("Account browser test timed out")), 30000);
  browser = execFile(executable, ["--headless", "--no-first-run", "--disable-background-networking",
    "--disable-extensions", `--user-data-dir=${join(stage, "profile")}`, `http://127.0.0.1:${server.address().port}/`], { windowsHide: true });
  browser.once("error", result.reject);
  browser.once("exit", (code) => result.reject(Error(`Browser exited before reporting: ${code}`)));
  const outcome = await result.promise;
  if (outcome !== "PASS") throw Error(outcome);
  console.log("Account session browser regression passed (synthetic daemon responses).");
} finally {
  clearTimeout(timer);
  if (browser && browser.exitCode === null && browser.signalCode === null) {
    const closed = new Promise(resolve => browser.once("close", resolve));
    browser.kill(); await closed;
  }
  server?.closeAllConnections();
  if (server?.listening) await new Promise(resolve => server.close(resolve));
  if (dirname(await realpath(stage)) === await realpath(tmpRoot) && relative(tmpRoot, stage).startsWith("run-")) {
    await rm(stage, { recursive: true, force: true, maxRetries: 6, retryDelay: 200 });
  }
}
