// Only the settings form and document routes of a newly spawned test daemon are forwarded.
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";

export async function startSettingsDaemon(desktop, stage) {
  const home = join(stage, "home");
  await mkdir(home);
  const token = randomUUID();
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/^(LOOM_|OTTER_|NEURO_)/i.test(name)));
  Object.assign(env, { APPDATA: home, LOCALAPPDATA: home, HOME: home, XDG_DATA_HOME: home,
    TMPDIR: stage, TMP: stage, TEMP: stage, LOOM_DAEMON_HOST: "127.0.0.1", LOOM_DAEMON_PORT: "0",
    LOOM_DAEMON_TOKEN: token, LOOM_CONTROL_PLANE_ROOT: join(home, "control"),
    LOOM_CONFIGURATION_ROOT: join(home, "config"), LOOM_LOG_DIR: join(home, "logs"),
    LOOM_RUN_STORE_PATH: join(home, "runs.db"), LOOM_MANAGED_CONFIG_APPS: "tea,hook,talk",
    LOOM_DISCOVER_LOCAL_DISPLAYS: "0" });
  const binary = resolve(desktop, "../../target/debug", process.platform === "win32" ? "loom-daemon.exe" : "loom-daemon");
  const child = spawn(binary, [], { env, cwd: home, windowsHide: true, stdio: ["ignore", "ignore", "pipe"] });
  const ready = Promise.withResolvers();
  const exited = new Promise(resolve => child.once("close", resolve));
  child.once("error", ready.reject);
  child.once("close", code => ready.reject(Error(`Fixture daemon exited before readiness: ${code}`)));
  const lines = createInterface({ input: child.stderr });
  lines.on("line", line => {
    const match = /listening on (http:\/\/127\.0\.0\.1:\d+)$/.exec(line);
    if (match) ready.resolve(match[1]);
  });
  const close = async () => { if (child.exitCode === null && !child.killed) child.kill(); await exited; };
  const timer = setTimeout(() => ready.reject(Error("Fixture daemon did not become ready")), 15000);
  let base;
  try { base = await ready.promise; } catch (error) { await close(); throw error; }
  finally { clearTimeout(timer); }
  return { close, async route(req, res) {
    const getForm = req.method === "GET" && /^\/settings\/(tea|hook|talk)$/.test(req.url);
    const document = /^(GET|PUT)$/.test(req.method) && /^\/v1\/configuration\/apps\/(tea|hook|talk)$/.test(req.url);
    const getSettings = req.method === "GET" && req.url === "/v1/settings";
    if (!getForm && !document && !getSettings) return false;
    let body = "";
    req.setEncoding("utf8");
    for await (const chunk of req) { body += chunk; if (body.length > 16384) throw Error("Oversized fixture write"); }
    const reply = await fetch(base + req.url, { method: req.method, headers: {
      authorization: `Bearer ${token}`, "content-type": "application/json",
    }, body: req.method === "PUT" ? body : undefined, redirect: "error", signal: AbortSignal.timeout(5000) });
    res.writeHead(reply.status, { "content-type": reply.headers.get("content-type"), "cache-control": "no-store" });
    res.end(await reply.text());
    return true;
  } };
}
