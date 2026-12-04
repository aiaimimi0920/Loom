import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import {
  closeSync, cpSync, existsSync, fstatSync, futimesSync, mkdirSync, mkdtempSync,
  openSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync,
} from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { ensureDevelopmentDependencies } from "../build-release/desktop-deps.mjs";

function fixture(t) {
  const repo = realpathSync(fileURLToPath(new URL("../..", import.meta.url)));
  const scratch = join(repo, ".tmp");
  mkdirSync(scratch, { recursive: true });
  assert.equal(realpathSync(scratch), scratch);
  const root = mkdtempSync(join(scratch, "loom-devdeps-"));
  t.after(() => {
    assert.equal(realpathSync(root), root);
    rmSync(root, { force: true, recursive: true });
  });
  const desktop = join(root, "desktop");
  const ui = join(root, "ui");
  const modules = join(desktop, "node_modules");
  const installed = join(modules, "@neuro", "ui");
  mkdirSync(join(ui, "dist", "chunks"), { recursive: true });
  mkdirSync(desktop);
  writeFileSync(join(ui, "package.json"), JSON.stringify({
    name: "@neuro/ui", version: "1.0.0", files: ["dist"],
    bin: Object.fromEntries(["rsbuild", "tauri", "tsc"].map((name) => [name, "dist/index.js"])),
  }));
  writeFileSync(join(ui, "dist", "index.js"), "#!/usr/bin/env node\n");
  writeFileSync(join(ui, "dist", "chunks", "colors.js"), "blue");
  writeFileSync(join(desktop, "package.json"), JSON.stringify({
    name: "desktop-fixture", version: "1.0.0", private: true, dependencies: { "@neuro/ui": "file:../ui" },
  }));
  writeFileSync(join(desktop, ".npmrc"), "install-links=true\n");
  const lock = join(desktop, "package-lock.json");
  const receipt = join(modules, ".loom-development-ci.sha256");
  let installs = 0;
  const install = () => {
    installs++;
    mkdirSync(join(modules, ".bin"), { recursive: true });
    for (const bin of ["rsbuild", "tauri", "tsc"]) {
      writeFileSync(join(modules, ".bin", bin + (process.platform === "win32" ? ".cmd" : "")), bin);
    }
    cpSync(ui, installed, { recursive: true });
    writeFileSync(join(modules, ".package-lock.json"), readFileSync(lock));
  };
  const run = (override = {}) => ensureDevelopmentDependencies(desktop, { npmVersion: "fixture", install, ...override });
  return { root, desktop, ui, modules, installed, lock, receipt, run, installs: () => installs };
}

test("receipt binds lock and manifest contents, config, installed lock, toolchain and every local UI chunk", (t) => {
  const f = fixture(t);
  writeFileSync(f.lock, '{"lockfileVersion":3}');
  assert.equal(f.run(), "installed");
  assert.equal(f.run(), "reused");
  const fd = openSync(f.lock, "r+");
  try {
    const original = fstatSync(fd);
    writeFileSync(fd, '{"lockfileVersion":2}');
    futimesSync(fd, original.atime, original.mtime);
  } finally {
    closeSync(fd);
  }
  assert.equal(f.run(), "installed", "same time and length do not identify a lockfile");
  const chunk = join("dist", "chunks", "colors.js");
  writeFileSync(join(f.ui, chunk), "pink");
  assert.equal(f.run(), "installed", "unchanged UI version and entry point are insufficient");
  writeFileSync(join(f.installed, chunk), "stale");
  assert.equal(f.run(), "installed", "a changed installed chunk must also invalidate the receipt");
  rmSync(join(f.installed, "dist", "index.js"));
  assert.equal(f.run(), "installed", "an incomplete distribution is repaired");
  writeFileSync(join(f.modules, ".package-lock.json"), "{}");
  assert.equal(f.run(), "installed");
  writeFileSync(join(f.desktop, ".npmrc"), "install-links=true\n# user config update\n");
  assert.equal(f.run(), "installed");
  const manifest = join(f.desktop, "package.json");
  writeFileSync(manifest, readFileSync(manifest, "utf8") + "\n");
  assert.equal(f.run(), "installed");
  assert.equal(f.run({ npmVersion: "different" }), "installed");
  assert.equal(f.run({ npmVersion: "different" }), "reused");
  assert.equal(f.installs(), 9);
});

test("a failed ci, stale file-package cache or mid-install input change cannot certify an install", (t) => {
  const f = fixture(t);
  writeFileSync(f.lock, "{}");
  f.run();
  writeFileSync(join(f.ui, "dist", "chunks", "colors.js"), "new");
  assert.throws(() => f.run({ install() { throw new Error("ci failed"); } }), /ci failed/);
  assert.equal(existsSync(f.receipt), false);
  assert.throws(() => f.run({ install() {} }), /did not produce matching/);
  assert.equal(existsSync(f.receipt), false);
  f.run();
  assert.throws(() => f.run({ npmVersion: "new", install() { writeFileSync(f.lock, "{ }"); } }), /did not produce matching/);
  assert.equal(existsSync(f.receipt), false);
});

test("a symlink cannot stand in for a desktop dependency input", (t) => {
  const f = fixture(t);
  const other = join(f.root, "other-lock.json");
  writeFileSync(other, "{}");
  try {
    symlinkSync(other, f.lock, "file");
  } catch (error) {
    if (process.platform !== "win32" || error.code !== "EPERM") throw error;
    t.skip("creating file symlinks requires Windows Developer Mode or elevated privileges");
    return;
  }
  assert.throws(f.run, /Expected a plain file|ELOOP/);
  assert.equal(f.installs(), 0);
  assert.equal(existsSync(f.receipt), false);
});

test("actual offline npm ci on a local file package installs once and reuses the result", (t) => {
  const f = fixture(t);
  const win = process.platform === "win32";
  const npm = (args) => execFileSync(win ? "cmd.exe" : "npm", win ? ["/d", "/c", "npm", ...args] : args,
    { cwd: f.desktop, env: { ...process.env, npm_config_cache: join(f.root, "cache"), npm_config_offline: "true" },
      stdio: "pipe", windowsHide: true });
  npm(["install", "--package-lock-only", "--no-audit", "--no-fund"]);
  let installs = 0;
  const run = () => ensureDevelopmentDependencies(f.desktop, { install() {
    installs++;
    npm(["ci", "--no-audit", "--no-fund", "--prefer-offline"]);
  } });
  assert.equal(run(), "installed");
  assert.equal(run(), "reused");
  assert.equal(installs, 1);
});
