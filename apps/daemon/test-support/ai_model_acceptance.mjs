// Opt-in Windows acceptance: uses real public downloads and a disposable daemon.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { copyFile, cp, mkdir, mkdtemp, readFile, realpath, stat, writeFile } from "node:fs/promises";
import { connect } from "node:net";
import { isAbsolute, join } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import {
  modelReceipt, recommendedModelFile, runtimeReceipt, verifiedDownloadReceipt,
} from "./ai_model_acceptance_receipt.mjs";

const [daemonBinary, temporaryRoot, verifiedStage] = process.argv.slice(2);
assert(process.platform === "win32" && process.arch === "x64", "requires Windows x64");
assert(daemonBinary && temporaryRoot && isAbsolute(daemonBinary) && /^C:[/\\]/i.test(temporaryRoot),
  "usage: node ai_model_acceptance.mjs <daemon> <disposable C: directory> [verified stage]");
const verifiedDownloads = verifiedStage
  ? verifiedDownloadReceipt(JSON.parse(await readFile(join(verifiedStage, "receipt.json"), "utf8")))
  : null;
const stage = await mkdtemp(join(temporaryRoot, "loom-ai-acceptance-"));
const binary = join(stage, "loom-daemon.exe");
const control = join(stage, "control");
if (verifiedDownloads) {
  await mkdir(join(control, "models"), { recursive: true });
  await cp(join(verifiedStage, "control", "runtimes"), join(control, "runtimes"), { recursive: true });
  await copyFile(join(verifiedStage, "control", "models", recommendedModelFile),
    join(control, "models", recommendedModelFile));
}
const token = randomUUID();
const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !/^(LOOM_|OTTER_|NEURO_)/i.test(key)));
Object.assign(env, {
  APPDATA: stage, LOCALAPPDATA: stage, HOME: stage, TMP: stage, TEMP: stage,
  LOOM_CONTROL_PLANE_ROOT: control, LOOM_CONFIGURATION_ROOT: join(stage, "configuration"),
  LOOM_DAEMON_HOST: "127.0.0.1", LOOM_DAEMON_PORT: "0", LOOM_DAEMON_TOKEN: token,
  LOOM_RUN_STORE_PATH: join(stage, "runs.sqlite3"), LOOM_LOG_DIR: join(stage, "logs"),
  LOOM_DISCOVER_LOCAL_DISPLAYS: "0",
});
await copyFile(daemonBinary, binary);
const ready = Promise.withResolvers();
const daemon = spawn(binary, [], { cwd: stage, env, windowsHide: true, stdio: ["ignore", "ignore", "pipe"] });
const closed = new Promise((resolve) => daemon.once("close", resolve));
daemon.once("error", ready.reject);
daemon.once("exit", (code) => ready.reject(Error(`daemon exited: ${code}`)));
createInterface({ input: daemon.stderr }).on("line", (line) => {
  const match = /listening on (http:\/\/127\.0\.0\.1:\d+)$/.exec(line);
  if (match) ready.resolve(match[1]);
});
const timeout = setTimeout(() => ready.reject(Error("daemon startup timed out")), 15000);
let killed = false;
const receipt = {};
try {
  const base = await ready.promise.finally(() => clearTimeout(timeout));
  const api = async (method, path, body) => {
    const response = await fetch(`${base}/v1/ai${path}`, {
      method, redirect: "error", signal: AbortSignal.timeout(65000),
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    assert(response.ok, `${method} ${path}: HTTP ${response.status}`);
    return response.json();
  };
  const wait = async (label, check, limit = 15000) => {
    const deadline = Date.now() + limit;
    do {
      const state = await check();
      if (state) return state;
      await delay(500);
    } while (Date.now() < deadline);
    throw Error(`${label} timed out`);
  };
  const inventory = () => api("GET", "/routing");
  const install = async (request, progressLog, summarize) => {
    const { id } = await api("POST", "/local-models/download", request);
    let last = -1;
    return wait(`download ${request.kind}`, async () => {
      const job = (await inventory()).download;
      assert(job?.id === id && typeof id === "string", "unexpected download job");
      assert(job.state !== "failed", `${request.kind} download failed`);
      const bucket = Math.floor(job.receivedBytes / (100 * 1024 * 1024));
      if (bucket !== last) { last = bucket; progressLog(job.receivedBytes); }
      return job.state === "completed" && summarize(job);
    }, 8 * 60 * 1000);
  };
  if (verifiedDownloads) {
    Object.assign(receipt, verifiedDownloads);
  } else {
    receipt.runtime = await install({ kind: "runtime" }, (bytes) => console.log(`runtime: ${bytes} bytes`), runtimeReceipt);
    receipt.model = await install({ kind: "recommended", id: "qwen25-15b" },
      (bytes) => console.log(`model: ${bytes} bytes`), modelReceipt);
  }
  const runtime = join(control, "runtimes", "llama-server", "llama-server.exe");
  assert((await stat(runtime)).isFile());
  const models = join(control, "models");
  const manual = "manual-copy.gguf";
  await mkdir(models, { recursive: true });
  await copyFile(join(models, recommendedModelFile), join(models, manual));
  assert((await inventory()).models.some(({ name }) => name === manual));
  const route = (mode, model, idleSeconds = 2) => api("PUT", "/routing", {
    mode, idleSeconds, local: { source: "managed", model },
  });
  const infer = () => api("POST", "/chat/completions", {
    stream: false, messages: [{ role: "user", content: "Return {\"ok\":true}." }],
    temperature: 0, max_tokens: 32, response_format: {
      type: "json_schema", json_schema: {
        name: "acceptance", strict: true, schema: {
          type: "object", properties: { ok: { const: true } }, required: ["ok"], additionalProperties: false,
        },
      },
    },
  });
  assert.equal((await route("local", manual)).runtime.state, "stopped");
  assert.deepEqual(JSON.parse((await infer()).choices[0].message.content), { ok: true });
  receipt.schema = true;
  assert.equal((await inventory()).runtime.state, "running");
  await wait("idle reap", async () => (await inventory()).runtime.state === "stopped");
  receipt.idleReap = true;
  await infer();
  await api("POST", "/runtime/stop", {});
  assert.equal((await inventory()).runtime.state, "stopped");
  receipt.manualStop = true;
  await route("local", recommendedModelFile);
  await infer();
  assert.equal((await route("gateway", recommendedModelFile)).runtime.state, "stopped");
  receipt.gatewayStop = true;
  await route("local", manual, 300);
  await infer();
  const cmd = await import("node:child_process");
  const processes = JSON.parse(await new Promise((resolve, reject) => {
    cmd.execFile("powershell.exe", ["-NoProfile", "-Command",
      `ConvertTo-Json -InputObject @(Get-CimInstance Win32_Process -Filter 'ParentProcessId = ${daemon.pid}' | Where-Object Name -eq llama-server.exe | Select-Object ProcessId,ExecutablePath,CommandLine) -Compress`],
    { windowsHide: true }, (error, stdout) => error ? reject(error) : resolve(stdout));
  }));
  assert.equal(processes.length, 1);
  const [runner] = processes;
  assert.equal((await realpath(runner.ExecutablePath)).toLowerCase(), (await realpath(runtime)).toLowerCase());
  const port = Number(/"--port"\s+"(\d+)"/.exec(runner.CommandLine)?.[1]);
  assert(port > 0);
  const listening = () => new Promise((resolve) => {
    const socket = connect({ host: "127.0.0.1", port, timeout: 500 });
    socket.once("connect", () => { socket.destroy(); resolve(true); });
    socket.once("timeout", () => { socket.destroy(); resolve(false); });
    socket.once("error", () => resolve(false));
  });
  assert(await listening());
  daemon.kill();
  killed = true;
  await closed;
  await wait("child exit after daemon termination", async () => {
    let alive = false;
    try { process.kill(runner.ProcessId, 0); alive = true; } catch (error) {
      if (error.code !== "ESRCH") throw error;
    }
    return !alive && !(await listening());
  });
  receipt.jobCleanup = true;
} finally {
  clearTimeout(timeout);
  if (!killed && daemon.exitCode === null && daemon.signalCode === null) daemon.kill();
  await closed;
  await writeFile(join(stage, "receipt.json"), `${JSON.stringify(receipt, null, 2)}\n`, { flag: "wx" });
  console.log(`Acceptance receipt: ${join(stage, "receipt.json")}`);
}
