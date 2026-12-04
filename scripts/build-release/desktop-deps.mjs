// Development candidates may reuse one completed npm ci; formal candidates never use this path.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  closeSync, constants, fstatSync, lstatSync, openSync, readFileSync, readdirSync, statSync,
  unlinkSync, writeFileSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const digest = (data) => createHash("sha256").update(data).digest("hex");
const receiptName = ".loom-development-ci.sha256";
const absent = (error) => error?.code === "ENOENT";

function directory(path) {
  const stat = lstatSync(path); // install-links=true: do not follow a junction to another checkout.
  if (!stat.isDirectory() || stat.isSymbolicLink()) throw new Error(`Expected a plain directory: ${path}`);
}

function file(path) {
  const fd = openSync(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
  try {
    const opened = fstatSync(fd, { bigint: true });
    const entry = lstatSync(path, { bigint: true });
    // Windows has no O_NOFOLLOW. Verify the path still names the opened, non-link
    // file, then read that handle so a subsequent replacement cannot redirect us.
    if (!opened.isFile() || !entry.isFile() || opened.dev !== entry.dev || opened.ino !== entry.ino) {
      throw new Error(`Expected a plain file: ${path}`);
    }
    return readFileSync(fd);
  } finally {
    closeSync(fd);
  }
}

function uiPayload(root) {
  directory(root);
  if (!lstatSync(join(root, "dist", "index.js")).isFile()) throw new Error(`Invalid Neuro UI entry point: ${root}`);
  const records = [["package.json", digest(file(join(root, "package.json")))]];
  function visit(relative) {
    const path = join(root, relative);
    directory(path);
    for (const name of readdirSync(path).sort()) {
      const child = `${relative}/${name}`;
      if (lstatSync(join(root, child)).isDirectory()) visit(child);
      else records.push([child, digest(file(join(root, child)))]);
    }
  }
  visit("dist");
  return digest(JSON.stringify(records));
}

function inputs(desktop, npmVersion) {
  const manifest = file(join(desktop, "package.json"));
  const spec = JSON.parse(manifest).dependencies?.["@neuro/ui"];
  if (typeof spec !== "string" || !spec.startsWith("file:") || spec.length <= 5) {
    throw new Error("Expected @neuro/ui to reference its local built package");
  }
  const key = digest(JSON.stringify([
    1, process.platform, process.arch, process.version, npmVersion,
    ...["NODE_ENV", "npm_config_omit", "npm_config_include", "npm_config_ignore_scripts", "npm_config_install_links"]
      .map((key) => process.env[key] ?? ""),
    digest(manifest), digest(file(join(desktop, "package-lock.json"))), digest(file(join(desktop, ".npmrc"))),
  ]));
  return { key, ui: uiPayload(resolve(desktop, spec.slice(5))) };
}

function installedKey(modules, { key, ui }) {
  try {
    directory(modules);
    directory(join(modules, "@neuro"));
    if (uiPayload(join(modules, "@neuro", "ui")) !== ui) return null;
    for (const tool of ["rsbuild", "tauri", "tsc"]) {
      const bin = join(modules, ".bin", tool + (process.platform === "win32" ? ".cmd" : ""));
      if (!statSync(bin).isFile()) return null;
    }
    return digest(JSON.stringify([key, ui, digest(file(join(modules, ".package-lock.json")))]));
  } catch (error) {
    if (absent(error)) return null;
    throw error;
  }
}

function npm(desktop, args, stdio) {
  const win = process.platform === "win32";
  return execFileSync(win ? "cmd.exe" : "npm", win ? ["/d", "/c", "npm", ...args] : args,
    { cwd: desktop, encoding: "utf8", stdio, windowsHide: true });
}

export function ensureDevelopmentDependencies(desktop, {
  npmVersion = npm(desktop, ["--version"], "pipe").trim(),
  install = () => npm(desktop, ["ci", "--no-audit", "--no-fund", "--prefer-offline"], "inherit"),
} = {}) {
  const modules = join(desktop, "node_modules");
  try { directory(modules); } catch (error) { if (!absent(error)) throw error; }
  const receipt = join(modules, receiptName);
  const before = inputs(desktop, npmVersion);
  let recorded;
  try { recorded = file(receipt).toString("utf8").trim(); }
  catch (error) { if (!absent(error)) throw error; }
  if (recorded && recorded === installedKey(modules, before)) return "reused";
  if (recorded !== undefined) unlinkSync(receipt);

  install();
  const after = inputs(desktop, npmVersion);
  const verified = installedKey(modules, after);
  if (after.key !== before.key || !verified) {
    throw new Error("npm ci did not produce matching desktop dependencies. Rebuild/sync @neuro/ui and check the lockfile and build tools.");
  }
  // A crash during this tiny write yields a non-matching receipt, never a cache hit.
  writeFileSync(receipt, `${verified}\n`, { flag: "wx" });
  return "installed";
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  console.log(`Development desktop dependencies: ${ensureDevelopmentDependencies(process.cwd())}`);
}
