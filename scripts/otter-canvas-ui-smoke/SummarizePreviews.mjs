// Compare completed, equally weighted fresh runs. Do not mix in tray-hidden or interrupted runs.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";

const mean = xs => xs.reduce((sum, n) => sum + n, 0) / xs.length;
const rounded = n => Number(n.toFixed(3));
const sum = (rows, key) => rows.reduce((total, row) => total + row[key], 0);
const memory = (samples, aggregate) => Object.fromEntries([["ws", "privateWSMiB"], ["commit", "commitMiB"]]
  .map(([field, name]) => [name, rounded(aggregate(samples.map(s => sum(s.rows, field) / 1048576)))]));
const averageMemory = rows => Object.fromEntries(Object.keys(rows[0]).map(key => [key, rounded(mean(rows.map(r => r[key])))]));
const dirs = process.argv.slice(2);
assert.ok(dirs.length > 0, "Pass one or more completed smoke run directories");
let fixtureKey, machineCores;
const runs = [];
for (const dir of dirs) {
  const read = async name => JSON.parse(await fs.readFile(path.join(dir, name), "utf8"));
  const [summary, fixture, phases, raw] = await Promise.all(
    ["summary.json", "hd-images.json", "hd-phases.json", "hd-resources.json"].map(read));
  assert.equal(summary.status, "passed");
  assert.equal(summary.unexpectedProcessesAfterCleanup, 0);
  assert.equal(raw.complete, true);
  const identity = JSON.stringify(fixture);
  fixtureKey ??= identity;
  machineCores ??= raw.cores;
  assert.equal(identity, fixtureKey, "Image fixtures differ");
  assert.equal(raw.cores, machineCores);
  const phase = name => {
    const p = phases.find(x => x.name === name);
    assert.ok(p, `Missing phase ${name}`);
    return p;
  };
  const between = (start, end) => {
    const matches = raw.samples.filter(s => s.time >= start && s.time < end);
    assert.ok(matches.length > 0, `No raw samples in time window ${start}..${end}`);
    return matches;
  };
  const cycles = [1, 2, 3].map(i => {
    const load = phase(`load-${i}`), loaded = phase(`loaded-${i}`), leave = phase(`leave-${i}`);
    const end = i === 3 ? phase("end").time : phase(`load-${i + 1}`).time;
    return {
      reads: leave.reads, decoded: loaded.schemes.length, loadMs: loaded.time - load.time,
      peak: memory(between(load.time, leave.time), xs => Math.max(...xs)),
      held: memory(between(leave.time - 3000, leave.time), mean),
      away: memory(between(end - 5000, end), mean),
    };
  });
  const samples = between(phase("load-1").time, phase("end").time);
  const first = samples[0], last = samples.at(-1);
  for (const s of samples) {
    assert.equal(s.rows.length, first.rows.length);
    assert.ok(s.rows.every(r => first.rows.some(p => p.id === r.id && p.start === r.start)), "PID identity changed");
  }
  const cpu = last.rows.reduce((total, r) => {
    const p = first.rows.find(p => p.id === r.id);
    return total + 100 * (r.cpu - p.cpu) / (r.t - p.t) / raw.cores;
  }, 0);
  runs.push({
    dir: path.resolve(dir), mode: summary.previewResources, cycles,
    empty: memory(between(phase("empty").time, phase("load-1").time), mean),
    peak: Object.fromEntries(Object.keys(cycles[0].peak).map(k => [k, Math.max(...cycles.map(c => c.peak[k]))])),
    held: averageMemory(cycles.map(c => c.held)), finalAway: cycles[2].away, cpuMachinePct: rounded(cpu),
    maxIntervalMs: Math.max(...samples.slice(1).map((s, i) => s.time - samples[i].time)),
    hostAvailableMiB: [raw.availableKiBStart, raw.availableKiBEnd].map(x => rounded(x / 1024)),
  });
}
const groups = {};
for (const mode of new Set(runs.map(r => r.mode))) {
  const group = runs.filter(r => r.mode === mode);
  groups[mode] = {
    runs: group.length, readsPerVisit: group.flatMap(r => r.cycles.map(c => c.reads)),
    ...Object.fromEntries(["empty", "peak", "held", "finalAway"].map(k => [k, averageMemory(group.map(r => r[k]))])),
    cpuMachinePct: rounded(mean(group.map(r => r.cpuMachinePct))),
  };
}
console.log(JSON.stringify({ cores: machineCores, groups, runs }, null, 2));
