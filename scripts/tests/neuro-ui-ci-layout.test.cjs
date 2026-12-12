const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');

const root = path.resolve(__dirname, '../..');
const loom = 'Project/Loom';
const design = 'nas_home/NeuroDesign';
const revision = '02420e8d129cf952c6bee3cda96ab7ebc95c2d67';
const workflows = [
  ['ci.yml', 'windows'],
  ['build-windows.yml', 'build'],
  ['release-tag.yml', 'release'],
  ['compile-windows.yml', 'compile'],
];
const read = (relative) => fs.readFileSync(path.join(root, relative), 'utf8');

test('local bootstrap uses the same reviewed NeuroDesign commit as clean CI builds', () => {
  const bootstrap = read('scripts/prepare_neuro_ui.py');
  assert.ok(bootstrap.includes(`REVISION = "${revision}"`));
  assert.ok(bootstrap.includes('https://github.com/aiaimimi0920/NeuroDesign.git'));
});

// Restrict extraction to the named job/step, so another job cannot satisfy a check.
function jobBody(source, name) {
  const match = source.match(new RegExp(`^  ${name}:\\r?\\n([\\s\\S]*?)(?=^  [\\w-]+:|(?![\\s\\S]))`, 'm'));
  assert.ok(match, `missing job: ${name}`);
  return match[1];
}

function steps(job) {
  return [...job.matchAll(/^      - name: ([^\r\n]+)\r?\n([\s\S]*?)(?=^      - name:|(?![\s\S]))/gm)]
    .map((match) => ({ name: match[1], body: match[2] }));
}

function stepChecks(job) {
  const ordered = steps(job);
  const index = (name) => {
    const position = ordered.findIndex((entry) => entry.name === name);
    assert.ok(position >= 0, `missing step: ${name}`);
    return position;
  };
  return {
    step: (name) => ordered[index(name)].body,
    before: (left, right) => assert.ok(index(left) < index(right), `${left} must precede ${right}`),
  };
}

function scalar(body, key, indent) {
  const match = body.match(new RegExp(`^${' '.repeat(indent)}${key}: ([^\\r\\n]+)\\r?$`, 'm'));
  assert.ok(match, `missing ${key}`);
  return match[1].replace(/^"(.*)"$/, '$1');
}

function blockList(body, key) {
  const match = body.match(new RegExp(`^          ${key}: \\|\\r?\\n((?:            [^\\r\\n]+\\r?\\n)+)`, 'm'));
  assert.ok(match, `missing ${key} list`);
  return match[1].trim().split(/\r?\n/).map((line) => line.trim());
}

function validateLayout(source, jobName, manifest, lock) {
  const job = jobBody(source, jobName);
  assert.match(job, new RegExp(`    defaults:\\r?\\n      run:\\r?\\n        working-directory: ${loom}\\r?\\n`));
  const { step, before } = stepChecks(job);
  const checkout = step(jobName === 'release' ? 'Checkout release ref' : 'Checkout');
  assert.equal(scalar(checkout, 'path', 10), loom);
  assert.equal(scalar(checkout, 'persist-credentials', 10), 'false');
  const dependency = step('Checkout Neuro UI source');
  assert.equal(scalar(dependency, 'repository', 10), 'aiaimimi0920/NeuroDesign');
  assert.equal(scalar(dependency, 'ref', 10), revision);
  assert.equal(scalar(dependency, 'path', 10), design);
  assert.equal(scalar(dependency, 'persist-credentials', 10), 'false');
  assert.equal(scalar(step('Setup Node.js'), 'node-version', 10), '22.22.2');
  if (['windows', 'build'].includes(jobName)) {
    const cache = step('Cache Neuro UI dependencies');
    assert.equal(scalar(dependency, 'id', 8), 'neuro-ui-source');
    assert.equal(scalar(step('Setup Node.js'), 'id', 8), 'node');
    assert.equal(scalar(job, 'NEURO_NPM_VERSION', 6), '11.21.1');
    assert.equal(scalar(step('Setup npm'), 'run', 8), 'npm install --global "npm@$env:NEURO_NPM_VERSION" --no-audit --no-fund');
    assert.match(cache, /uses: actions\/cache@[a-f0-9]{40}\b/);
    assert.equal(scalar(cache, 'path', 10), `${design}/node_modules`);
    const key = scalar(cache, 'key', 10);
    for (const input of ['runner.os', 'runner.arch', 'steps.neuro-ui-source.outputs.commit', 'steps.node.outputs.node-version', 'env.NEURO_NPM_VERSION']) {
      assert.ok(key.includes(`\${{ ${input} }}`), `cache key missing ${input}`);
    }
    assert.ok(key.includes(`\${{ hashFiles('${design}/package-lock.json', '${design}/package.json', '${design}/.npmrc') }}`));
    assert.doesNotMatch(cache, /restore-keys:/);
    assert.match(step('Install Neuro UI dependencies'), /steps\.neuro-ui-nm\.outputs\.cache-hit != 'true'/);
    before('Checkout Neuro UI source', 'Cache Neuro UI dependencies');
    before('Setup npm', 'Cache Neuro UI dependencies');
    before('Cache Neuro UI dependencies', 'Install Neuro UI dependencies');
  } else {
    assert.equal(scalar(step('Setup npm'), 'run', 8), 'npm install --global npm@11.21.1 --no-audit --no-fund');
    assert.doesNotMatch(job, /node_modules|actions\/cache@/);
    assert.doesNotMatch(step('Install Neuro UI dependencies'), /^        if:/m);
    assert.equal(scalar(step('Setup Node.js'), 'cache', 10), 'npm');
  }
  for (const [name, command] of [
    ['Install Neuro UI dependencies', 'npm ci --no-audit --no-fund'],
    ['Build Neuro UI library', 'node scripts/build.mjs --library --theme neuro'],
  ]) {
    assert.equal(scalar(step(name), 'working-directory', 8), design);
    assert.equal(scalar(step(name), 'run', 8), command);
  }
  before('Checkout Neuro UI source', 'Install Neuro UI dependencies');
  before('Setup Node.js', 'Setup npm');
  before('Setup npm', 'Install Neuro UI dependencies');
  before('Install Neuro UI dependencies', 'Build Neuro UI library');
  before('Build Neuro UI library', ['windows', 'compile'].includes(jobName) ? 'Install desktop dependencies' : 'Build standalone Loom release');
  const localPackage = manifest.dependencies['@neuro/ui'];
  assert.ok(localPackage.startsWith('file:'));
  assert.equal(lock.packages[''].dependencies['@neuro/ui'], localPackage);
  assert.equal(lock.packages['node_modules/@neuro/ui'].resolved, localPackage);
  assert.equal(
    path.posix.normalize(path.posix.join(loom, 'apps/desktop', localPackage.slice(5))),
    `${design}/packages/react/neuro-ui`,
    'checkout layout must resolve the committed local package',
  );
  assert.deepEqual(blockList(step('Cache Rust build'), 'workspaces'), [
    `${loom} -> target`,
    `${loom}/apps/desktop/src-tauri -> target`,
    ...(['windows', 'build', 'release'].includes(jobName) ? [`${loom}/framework-packages/runtime-host -> target`] : []),
  ]);
  if (jobName === 'windows') {
    for (const name of ['Install desktop dependencies', 'Typecheck desktop frontend', 'Test desktop frontend services', 'Exercise AI settings in Chromium', 'Build desktop frontend']) {
      assert.equal(scalar(step(name), 'working-directory', 8), `${loom}/apps/desktop`);
    }
    for (const [name, suite] of [
      ['Exercise AI settings in Chromium', 'ai-models'],
      ['Exercise Settings persistence in Chromium', 'settings'],
      ['Exercise virtual screens and image import in Chromium', 'virtual-screens'],
    ]) {
      assert.equal(scalar(step(name), 'working-directory', 8), `${loom}/apps/desktop`);
      assert.equal(scalar(step(name), 'if', 8), "needs.change-scope.outputs.run_desktop_ui == 'true'");
      assert.equal(scalar(step(name), 'run', 8), `npm run test:account-browser -- ${suite}`);
      before('Install desktop dependencies', name);
    }
    assert.equal(scalar(step('Upload effective-code-line report'), 'path', 10), `${loom}/artifacts/effective-code-lines.json`);
    assert.equal(scalar(step('Retain windows quality evidence'), 'path', 10), `${loom}/artifacts/quality`);
  } else if (jobName === 'build') {
    assert.equal(scalar(source, 'group', 2),
      "build-windows-${{ github.event_name }}-${{ github.event_name == 'workflow_dispatch' && github.run_id || github.ref }}");
    assert.deepEqual(blockList(step('Upload bounded smoke phase diagnostics'), 'path'), [
      `${loom}/target/runtime-smoke/latest/mcp-smoke-diagnostic.json`,
      `${loom}/target/runtime-smoke/plugin-boundary/plugin-boundary-diagnostic.json`,
    ]);
    const packageRoot = `${loom}/release/Loom/\${{ env.LOOM_VERSION }}`;
    assert.deepEqual(blockList(step('Retain Windows candidate verification evidence'), 'path'), [
      `${packageRoot}/manifest.json`,
      `${packageRoot}/checksums.sha256`,
      `${packageRoot}/provenance/build-provenance.json`,
    ]);
    assert.equal(scalar(step('Download checked native inputs from this workflow run'), 'path', 10), `${loom}/.tmp/libaria2-ci`);
    assert.match(step('Build standalone Loom release'), /if \(\$env:CI_STAGE_ONLY -eq 'true'\) \{ \$arguments \+= "-SkipDesktopZip" \}/);
    assert.match(step('Verify standalone Loom release'), /if \(\$env:CI_STAGE_ONLY -eq 'true'\) \{ \$arguments \+= "-VerifyCiStaging" \}/);
    assert.match(step('Verify standalone Loom release'), /"-RunSmoke"[\s\S]+"-RunOptionalPluginSmoke"/);
    const archives = 'Retain manually requested Windows archives';
    assert.equal(scalar(step(archives), 'if', 8), "github.event_name == 'workflow_dispatch'");
    assert.deepEqual(blockList(step(archives), 'path'), [
      `${packageRoot}/packages/*.zip`,
      `${packageRoot}/packages/*.zip.sha256`,
    ]);
    before('Verify standalone Loom release', archives);
  } else if (jobName === 'compile') {
    for (const name of ['Install desktop dependencies', 'Compile desktop executable without bundling']) {
      assert.equal(scalar(step(name), 'working-directory', 8), `${loom}/apps/desktop`);
    }
    assert.equal(scalar(step('Retain compilation evidence only'), 'path', 10), `${loom}/artifacts/compilation.json`);
  } else {
    const inputsRoot = `${loom}/release/Loom/publish-inputs`;
    assert.equal(scalar(step('Download checked native inputs from this workflow run'), 'path', 10), `${loom}/.tmp/libaria2-ci`);
    const assembly = 'Assemble verified binary and corresponding source together';
    assert.match(step(assembly), /-NeuroRoot \.\.\/\.\.\/nas_home\/NeuroDesign -NativeRoot \.tmp\/libaria2-ci/);
    before('Download checked native inputs from this workflow run', 'Build standalone Loom release');
    before('Verify and smoke standalone Loom release', assembly);
    assert.doesNotMatch(step('Build standalone Loom release'), /-SkipDesktopZip/);
    assert.doesNotMatch(step('Verify and smoke standalone Loom release'), /-VerifyCiStaging/);
    before(assembly, 'Transfer the verified binaries and source as a single artifact');
    assert.equal(scalar(step('Retain release input manifest'), 'path', 10), `${inputsRoot}/release-inputs.json`);
    assert.equal(scalar(step('Transfer the verified binaries and source as a single artifact'), 'path', 10), `${inputsRoot}/`);
  }
}

test('publication verifies the same-run transfer before attesting or uploading all six assets', () => {
  const { step, before } = stepChecks(jobBody(read('.github/workflows/release-tag.yml'), 'publish'));
  const checkout = step('Checkout release ref');
  assert.doesNotMatch(checkout, /^          path:/m);
  assert.equal(scalar(checkout, 'persist-credentials', 10), 'false');
  const inputsRoot = 'release-inputs';
  const packages = `${inputsRoot}/packages`;
  const binary = `${packages}/Loom-\${{ env.LOOM_TAG }}-windows-x64.zip`;
  const sdk = `${packages}/Loom-Plugin-SDK-\${{ env.LOOM_TAG }}-windows-x64.zip`;
  const source = `${packages}/Loom-\${{ env.LOOM_TAG }}-corresponding-source.tar.gz`;
  assert.equal(scalar(step('Download the verified release inputs'), 'path', 10), inputsRoot);
  assert.deepEqual(blockList(step('Attest release build provenance'), 'subject-path'), [`${packages}/*.zip`, `${packages}/*.tar.gz`]);
  assert.equal(scalar(step('Attest release SBOM'), 'subject-path', 10), binary);
  assert.equal(scalar(step('Attest release SBOM'), 'sbom-path', 10), `${inputsRoot}/sbom/Loom-\${{ env.LOOM_TAG }}.cdx.json`);
  assert.equal(scalar(step('Create verified draft release'), 'body_path', 10), 'docs/GITHUB_RELEASE_BODY.md');
  assert.equal(scalar(step('Create verified draft release'), 'fail_on_unmatched_files', 10), 'true');
  assert.deepEqual(blockList(step('Create verified draft release'), 'files'), [binary, sdk, source].flatMap((asset) => [asset, `${asset}.sha256`]));
  assert.equal(scalar(step('Verify assets and publish draft release'), 'LOOM_PACKAGE_DIRECTORY', 10), inputsRoot);
  const verification = 'Verify the transferred release inputs';
  before('Download the verified release inputs', verification);
  for (const target of ['Attest release build provenance', 'Attest release SBOM', 'Create verified draft release']) {
    before(verification, target);
  }
  for (const name of ['Check release publication state', verification, 'Verify assets and publish draft release', 'Remove failed draft release']) {
    assert.ok(step(name).includes('require(`${process.env.GITHUB_WORKSPACE}/.github/scripts/release-publication.cjs`)'));
  }
});

const manifest = JSON.parse(read('apps/desktop/package.json'));
const lock = JSON.parse(read('apps/desktop/package-lock.json'));
for (const [file, job] of workflows) {
  test(`${file} resolves and builds the pinned local UI before consuming it`, () => {
    validateLayout(read(`.github/workflows/${file}`), job, manifest, lock);
  });
}

test('the layout guard rejects checkout, pin, order, and action-path regressions', () => {
  const source = read('.github/workflows/ci.yml');
  const reversedBuild = source.replace(
    /(^      - name: Install Neuro UI dependencies\r?\n[\s\S]*?)(^      - name: Build Neuro UI library\r?\n[\s\S]*?)(?=^      - name:)/m,
    '$2$1',
  );
  const mutations = [
    source.replace(`path: ${loom}`, 'path: Loom'),
    source.replace(`ref: ${revision}`, 'ref: main'),
    source.replace('${{ steps.neuro-ui-source.outputs.commit }}', revision.slice(0, 8)),
    source.replace('${{ runner.arch }}', 'x64'),
    reversedBuild,
    source.replace(`${loom}/artifacts/effective-code-lines.json`, 'artifacts/effective-code-lines.json'),
  ];
  for (const changed of mutations) {
    assert.notEqual(changed, source, 'negative control must change the workflow');
    assert.throws(() => validateLayout(changed, 'windows', manifest, lock));
  }
});

test('tag releases cannot skip npm ci on a cache hit', () => {
  const source = read('.github/workflows/release-tag.yml');
  const changed = source.replace('      - name: Install Neuro UI dependencies', "$&\n        if: steps.cache.outputs.cache-hit != 'true'");
  assert.notEqual(changed, source);
  assert.throws(() => validateLayout(changed, 'release', manifest, lock));
});

test('non-UI jobs retain their independent root checkout', () => {
  const ci = read('.github/workflows/ci.yml');
  for (const name of ['linux', 'plugin-security', 'plugin-sdk-clean-host']) {
    const job = jobBody(ci, name);
    assert.doesNotMatch(job, /NeuroDesign|working-directory: Project\/Loom/);
    const checkout = steps(job).find((entry) => /uses: actions\/checkout@/.test(entry.body));
    assert.ok(checkout, `missing root checkout: ${name}`);
    assert.doesNotMatch(checkout.body, /^          path:/m);
  }
  const release = jobBody(read('.github/workflows/release-tag.yml'), 'dependency-security');
  assert.match(release, /uses: \.\/\.github\/workflows\/dependency-security\.yml/);
  assert.doesNotMatch(release, /NeuroDesign|Project\/Loom/);
  assert.equal(read('apps/desktop/.npmrc').trim(), 'install-links=true');
});

test('optional plugin sources are pinned test inputs, not desktop build inputs', () => {
  const action = read('.github/actions/checkout-plugin-fixtures/action.yml');
  assert.match(action, /repository: aiaimimi0920\/loom-plugin\r?\n\s+ref: [0-9a-f]{40}\r?\n/);
  assert.match(action, /persist-credentials: false/);
  const ci = read('.github/workflows/ci.yml');
  const windows = jobBody(ci, 'windows');
  assert.match(windows, /path: Project\/loom-plugin/);
  assert.match(windows, /--run-ignored only --no-tests=fail -E 'test\(independent_image_search_server_executes_through_mcp_framework\)'/);
  const sdk = jobBody(ci, 'plugin-sdk-clean-host');
  assert.ok(sdk.indexOf('Checkout optional reference capability') > sdk.indexOf('Exercise capability SDK templates without source imports'));
  assert.match(sdk, /-PackageSourceRoot "\$env:LOOM_PLUGIN_SOURCE_ROOT\\capability\\text-translation"/);
  for (const [file, name] of [['build-windows.yml', 'build'], ['release-tag.yml', 'release']]) {
    const body = jobBody(read(`.github/workflows/${file}`), name);
    assert.ok(body.indexOf('Checkout optional plugin smoke fixtures') > body.indexOf('Build standalone Loom release'));
    const verifier = steps(body).find((step) => step.body.includes('scripts\\verify-release.ps1'));
    assert.ok(verifier, `missing standalone verifier: ${file}`);
    for (const flag of ['-RunSmoke', '-RunOptionalPluginSmoke', '-RequireCleanSource', '-FrameworkArtifactRoot']) {
      assert.ok(verifier.body.includes(`"${flag}"`), `missing verifier option ${flag}: ${file}`);
    }
    assert.match(verifier.body, /"-NativeBridgeProbeExecutable", \(Join-Path \$PWD 'target\\release\\examples\\bridge_probe\.exe'\)/);
    if (file === 'build-windows.yml') {
      assert.match(verifier.body, /if \(\$env:EXTENDED_SMOKE -eq 'true'\) \{\r?\n\s+\$arguments \+= @\("-RunOptionalPluginSmoke"/);
      assert.match(body, /name: Build optional runtime framework fixtures[^\r\n]*\r?\n\s+if: needs\.change-scope\.outputs\.extended == 'true'/);
    } else {
      assert.doesNotMatch(verifier.body, /EXTENDED_SMOKE/);
    }
  }
});
