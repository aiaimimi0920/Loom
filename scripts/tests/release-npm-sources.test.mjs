import { spawnSync } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { comparePackagedCode, planNpmSources } from '../release-npm-sources.mjs';

const repo = fileURLToPath(new URL('../..', import.meta.url));
const read = file => JSON.parse(fs.readFileSync(path.join(repo, file), 'utf8'));

test('the actual desktop lock has a source policy for every npm runtime package', () => {
  const lock = read('apps/desktop/package-lock.json');
  const policy = read('security/release-npm-sources.json');
  const plan = planNpmSources(lock);
  assert.ok(plan.length > 40);
  assert.ok(plan.every(({ resolved }) => resolved.startsWith('https://registry.npmjs.org/')));
  assert.ok(plan.some(({ id, pin }) => id.startsWith('react@') && pin.length === 2));
  assert.ok(plan.some(({ id, pin }) => id.startsWith('react-remove-scroll-bar@') && pin.length === 4));
  assert.ok(plan.some(({ id, pin }) => id.startsWith('@radix-ui/') && pin === undefined));
  assert.ok(!plan.some(({ id }) => id.startsWith('@neuro/ui@')));
  const runtime = plan[0];
  assert.throws(() => planNpmSources({
    ...lock, packages: { ...lock.packages, [runtime.location]: { ...lock.packages[runtime.location], resolved: 'http://example.org/a.tgz' } },
  }, policy), /Unpinned npm source input/);
  const radix = plan.find(({ id }) => id.startsWith('@radix-ui/'));
  const unreviewed = { ...lock.packages[radix.location], version: '9.9.9', resolved: radix.resolved.replace(/-\d+\.\d+\.\d+\.tgz$/, '-9.9.9.tgz') };
  assert.throws(() => planNpmSources({
    ...lock, packages: { ...lock.packages, [radix.location]: unreviewed },
  }), /Unpinned npm source input/);
  assert.throws(() => planNpmSources(lock, {
    ...policy, upstream: { ...policy.upstream, 'removed@1.2.3': ['example/package', 'a'.repeat(40)] },
  }), /stale upstream pins/);
});

test('reference archive comparison permits only metadata drift', t => {
  const tmp = path.join(repo, '.tmp');
  fs.mkdirSync(tmp, { recursive: true });
  assert.equal(fs.realpathSync(tmp).toLowerCase(), tmp.toLowerCase(), 'test scratch must not be a junction');
  const root = fs.mkdtempSync(path.join(tmp, 'npm-source-test-'));
  t.after(() => {
    assert.equal(path.dirname(fs.realpathSync(root)).toLowerCase(), tmp.toLowerCase());
    fs.rmSync(root, { recursive: true, force: true });
  });
  fs.mkdirSync(path.join(root, 'package'));
  const make = (name, body, version) => {
    fs.writeFileSync(path.join(root, 'package/index.js'), body);
    fs.writeFileSync(path.join(root, 'package/package.json'), JSON.stringify({ version }));
    const archive = path.join(root, `${name}.tgz`);
    const result = spawnSync('tar', ['-czf', archive, '-C', root, 'package/package.json', 'package/index.js']);
    assert.equal(result.status, 0, String(result.stderr));
    return archive;
  };
  const reference = make('reference', 'a()', '1.0.0');
  assert.doesNotThrow(() => comparePackagedCode(make('current', 'a()', '1.0.1'), reference));
  assert.throws(() => comparePackagedCode(make('changed', 'b()', '1.0.1'), reference), /does not match the shipped code/);
});
