import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { Readable, Transform } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { fileURLToPath } from 'node:url';
import reviewedSources from '../security/release-npm-sources.json' with { type: 'json' };

const commitPattern = /^[0-9a-f]{40}$/;
const repoPattern = /^[a-z\d][\w.-]*\/[a-z\d][\w.-]*$/i;
const namePattern = /^(?:@[a-z\d][\w.-]*\/)?[a-z\d][\w.-]*$/;
const versionPattern = /^\d+\.\d+\.\d+(?:-[a-z\d.-]+)?$/i;
const integrityPattern = /^sha512-[A-Za-z0-9+/]{86}==$/;
const neuroPath = 'file:../../../../nas_home/NeuroDesign/packages/react/neuro-ui';
const digest = value => createHash('sha256').update(value).digest('hex');
const readJson = file => JSON.parse(fs.readFileSync(file, 'utf8'));

function registryUrl(name, version) {
  return `https://registry.npmjs.org/${name}/-/${name.split('/').at(-1)}-${version}.tgz`;
}

function sourceCatalog(policy) {
  if (policy.schemaVersion !== 1) throw new Error('Unsupported npm source inventory.');
  const catalog = new Map();
  for (const id of [...policy.packagedSource, ...Object.keys(policy.upstream)]) {
    const split = id.lastIndexOf('@');
    const name = id.slice(0, split);
    const version = id.slice(split + 1);
    if (!namePattern.test(name) || !versionPattern.test(version) || catalog.has(id)) {
      throw new Error(`Invalid or duplicate npm source pin: ${id}`);
    }
    const pin = Object.hasOwn(policy.upstream, id) ? policy.upstream[id] : undefined;
    if (pin) {
      if (!Array.isArray(pin) || ![2, 4].includes(pin.length) || !repoPattern.test(pin[0]) || !commitPattern.test(pin[1]) ||
          (pin.length === 4 && (!versionPattern.test(pin[2]) || pin[2] === version || !integrityPattern.test(pin[3])))) {
        throw new Error(`Invalid upstream source pin: ${id}`);
      }
    } else if (!name.startsWith('@radix-ui/') && name !== '@types/react' && name !== '@types/react-dom') {
      throw new Error(`Preferred source location is not recorded for ${id}`);
    }
    catalog.set(id, { id, resolved: registryUrl(name, version), pin, referenceUrl: pin?.length === 4 ? registryUrl(name, pin[2]) : undefined });
  }
  return catalog;
}

export function planNpmSources(lock, policy = reviewedSources) {
  if (lock.lockfileVersion !== 3) throw new Error('Unsupported npm source inventory.');
  // The lock can select a reviewed entry, never supply a network destination.
  const catalog = sourceCatalog(policy);
  const packages = [];
  const usedPins = new Set();
  for (const [location, spec] of Object.entries(lock.packages)) {
    if (!location || spec.dev) continue;
    if (location === 'node_modules/@neuro/ui' && spec.resolved === neuroPath) continue;
    const id = `${location.split('node_modules/').at(-1)}@${spec.version}`;
    const entry = catalog.get(id);
    if (!location.startsWith('node_modules/') || !entry || spec.resolved !== entry.resolved || !integrityPattern.test(spec.integrity)) {
      throw new Error(`Unpinned npm source input: ${id}`);
    }
    usedPins.add(id);
    packages.push({ ...entry, location, integrity: spec.integrity });
  }
  if (!packages.length || usedPins.size !== catalog.size) {
    throw new Error('Runtime npm source inventory is empty or contains stale upstream pins.');
  }
  return packages;
}

async function download(url, output, maxBytes, integrity) {
  const result = await fetch(url, { signal: AbortSignal.timeout(180_000), redirect: 'error' });
  if (!result.ok || !result.body) throw new Error(`Source download HTTP ${result.status}: ${url}`);
  const sha256 = createHash('sha256');
  const sha512 = createHash('sha512');
  let bytes = 0;
  const check = new Transform({
    transform(chunk, _encoding, done) {
      bytes += chunk.length;
      if (bytes > maxBytes) return done(new Error(`Oversized source download: ${url}`));
      sha256.update(chunk);
      sha512.update(chunk);
      done(null, chunk);
    },
  });
  await pipeline(Readable.fromWeb(result.body), check, fs.createWriteStream(output, { flags: 'wx' }));
  if (!bytes || (integrity && `sha512-${sha512.digest('base64')}` !== integrity)) {
    throw new Error(`Empty source archive or npm integrity mismatch: ${url}`);
  }
  return { path: path.basename(output), sha256: sha256.digest('hex'), bytes, url };
}

function tarBytes(args) {
  const result = spawnSync('tar', args, { maxBuffer: 8 * 1024 * 1024, timeout: 60_000 });
  if (result.error || result.status !== 0) throw new Error(`Cannot inspect npm source archive: ${result.error ?? result.stderr}`);
  return result.stdout;
}
const tarText = args => tarBytes(args).toString('utf8');

export function comparePackagedCode(current, reference) {
  const fileDigests = archive => {
    const files = tarText(['-tf', archive]).split(/\r?\n/).filter(Boolean);
    if (files.length > 200 || new Set(files).size !== files.length ||
        files.some(file => !/^package\/(?:[\w.-]+\/)*[\w.-]+$/.test(file) || file.split('/').includes('..'))) {
      throw new Error('Unsupported npm reference archive layout.');
    }
    return files.filter(file => file !== 'package/package.json').sort()
      .map(file => [file, digest(tarBytes(['-xOf', archive, file]))]);
  };
  const expected = fileDigests(reference);
  if (!expected.length || JSON.stringify(fileDigests(current)) !== JSON.stringify(expected)) {
    throw new Error('npm authored source reference does not match the shipped code.');
  }
}

// Inspect registry bytes without extracting paths from a third-party archive.
function verifyPackagedSource(root, id) {
  const files = tarText(['-tf', root]).split(/\r?\n/);
  if (id.startsWith('@types/')) {
    if (!files.some(file => file.endsWith('/index.d.ts')) || files.some(file => /\.(?:mjs|cjs)$/.test(file))) {
      throw new Error(`Expected a declaration-only package: ${id}`);
    }
    return 'type-declarations';
  }
  for (const file of files) {
    if (!/^package\/(?:[\w.-]+\/)*[\w.-]+\.mjs\.map$/.test(file)) continue;
    const { sources, sourcesContent } = JSON.parse(tarText(['-xOf', root, file]));
    if (Array.isArray(sources) && sources.length && sources.length === sourcesContent?.length &&
        sourcesContent.every(content => typeof content === 'string' && content.trim())) {
      return 'embedded-source-map';
    }
  }
  throw new Error(`No complete authored-source map in ${id}`);
}

async function collect(lockPath, output) {
  const plan = planNpmSources(readJson(lockPath));
  fs.mkdirSync(output);
  const upstream = new Map();
  const records = [];
  // Bounded parallelism, with archives deduplicated by repository + immutable revision.
  for (let index = 0; index < plan.length; index += 6) {
    const batch = await Promise.all(plan.slice(index, index + 6).map(async entry => {
      const { id, location, resolved, integrity, pin, referenceUrl } = entry;
      const archive = path.join(output, `npm-${digest(location).slice(0, 24)}.tgz`);
      const registry = await download(resolved, archive, 20 * 1024 * 1024, integrity);
      if (!pin) return { id, location, registry, preferred: verifyPackagedSource(archive, id) };
      const [repo, commit, , referenceIntegrity] = pin;
      let registryReference;
      if (referenceUrl) {
        const file = path.join(output, `npm-reference-${digest(location).slice(0, 24)}.tgz`);
        registryReference = await download(referenceUrl, file, 20 * 1024 * 1024, referenceIntegrity);
        comparePackagedCode(archive, file);
      }
      const key = `${repo}@${commit}`;
      if (!upstream.has(key)) {
        const url = `https://codeload.github.com/${repo}/tar.gz/${commit}`;
        upstream.set(key, download(url, path.join(output, `git-${digest(key).slice(0, 24)}.tar.gz`), 150 * 1024 * 1024));
      }
      return { id, location, registry, registryReference, preferred: { repo, commit, ...(await upstream.get(key)) } };
    }));
    records.push(...batch);
  }
  fs.writeFileSync(path.join(output, 'inventory.json'), JSON.stringify({ schemaVersion: 1, packages: records }, null, 2) + '\n', { flag: 'wx' });
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [, , lock, output] = process.argv;
  if (!lock || !output || process.argv.length !== 4) throw new Error('Usage: release-npm-sources.mjs LOCK NEW_OUTPUT');
  await collect(lock, output);
}
