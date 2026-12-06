const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const publication = require("../../.github/scripts/release-publication.cjs");
const recovery = require("../../.github/scripts/release-recovery.cjs");
const sourceCommit = "a".repeat(40);
const tagObject = "b".repeat(40);

function gitRef(sha = sourceCommit, type = "commit") {
  return {
    getRef: async ({ ref }) => {
      assert.equal(ref, "tags/V1.2.3");
      return { data: { ref: `refs/${ref}`, object: { sha, type } } };
    },
    getTag: async ({ tag_sha }) => {
      assert.equal(tag_sha, tagObject);
      return { data: { object: { sha: sourceCommit, type: "commit" } } };
    },
  };
}

test("release resolution binds both lightweight and annotated tags to the workflow event", async () => {
  for (const [object, type] of [[sourceCommit, "commit"], [tagObject, "tag"]]) {
    const args = { github: { rest: { git: gitRef(object, type) } }, tag: "V1.2.3" };
    assert.equal(await publication.resolveReleaseTag({ ...args, eventSha: object }), sourceCommit);
    await assert.rejects(publication.resolveReleaseTag({ ...args, eventSha: "c".repeat(40) }), /differs from the workflow event/);
  }
});

test("automatic release trigger accepts only canonical numeric version tags", () => {
  const workflow = fs.readFileSync(path.join(__dirname, "../../.github/workflows/release-tag.yml"), "utf8");
  const pushTags = workflow.match(/^  push:\r?\n    tags:\r?\n((?:      .*\r?\n)+)/m);
  assert.ok(pushTags, "Release workflow must declare its automatic tag filter");
  const patterns = [...pushTags[1].matchAll(/^      - '([^']+)'\r?$/gm)].map((match) => match[1]);
  // GitHub's filter syntax supports [0-9]+ as one or more digits, not shell glob syntax.
  assert.deepEqual(patterns, ["V[0-9]+.[0-9]+.[0-9]+"]);
  const numericTag = new RegExp(`^${patterns[0].replaceAll(".", "\\.")}$`);
  for (const tag of ["V0.2.0", "V1.2.3", "V12.34.567"]) {
    assert.equal(numericTag.test(tag), true, tag);
  }
  for (const tag of ["V0.2.0-public", "V0.2.0-sdk", "V1.2.3-rc.1", "V1.2.3+build", "Vx.y.z", "V1.2", "v1.2.3", "V1/2/3"]) {
    assert.equal(numericTag.test(tag), false, tag);
  }
});

test("publication still rejects noncanonical tags before any GitHub request", async () => {
  let requests = 0;
  const github = {
    paginate: async () => { requests += 1; return []; },
    rest: { repos: { listReleases() {} } },
  };
  for (const tag of ["V0.2.0-public", "V0.2.0-sdk", "V1.2.3-rc.1", "v1.2.3"]) {
    await assert.rejects(publication.assertReleaseAbsent({ github, owner: "owner", repo: "repo", tag }), /Release tag must match/);
  }
  assert.equal(requests, 0);
  await publication.assertReleaseAbsent({ github, owner: "owner", repo: "repo", tag: "V12.34.567" });
  assert.equal(requests, 1);
});

function makePackage(tag) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "loom-release-"));
  for (const directory of ["packages", "sbom", "provenance"]) {
    fs.mkdirSync(path.join(root, directory));
  }
  const packageNames = [
    `Loom-${tag}-windows-x64.zip`,
    `Loom-${tag}-windows-x64.zip.sha256`,
    `Loom-CLI-${tag}-windows-x64.zip`,
    `Loom-CLI-${tag}-windows-x64.zip.sha256`,
    `Loom-Plugin-SDK-${tag}-windows-x64.zip`,
    `Loom-Plugin-SDK-${tag}-windows-x64.zip.sha256`,
    `Loom-${tag}-corresponding-source.tar.gz`,
    `Loom-${tag}-corresponding-source.tar.gz.sha256`,
  ];
  for (const name of packageNames) fs.writeFileSync(path.join(root, "packages", name), name);
  fs.writeFileSync(path.join(root, "sbom", `Loom-${tag}.cdx.json`), "{}");
  fs.writeFileSync(path.join(root, "provenance", "build-provenance.json"), "{}");
  fs.writeFileSync(path.join(root, "manifest.json"), "{}");
  fs.writeFileSync(path.join(root, "checksums.sha256"), "checksums");
  return root;
}

test("release asset contract rejects missing, extra, size, and digest drift", async () => {
  const root = makePackage("V1.2.3");
  const expected = publication.collectExpectedAssets(root, "V1.2.3");
  assert.deepEqual(expected.map((item) => item.name), [
    "Loom-V1.2.3-windows-x64.zip",
    "Loom-V1.2.3-windows-x64.zip.sha256",
    "Loom-Plugin-SDK-V1.2.3-windows-x64.zip",
    "Loom-Plugin-SDK-V1.2.3-windows-x64.zip.sha256",
    "Loom-V1.2.3-corresponding-source.tar.gz",
    "Loom-V1.2.3-corresponding-source.tar.gz.sha256",
  ]);
  const actual = expected.map((item, id) => ({
    id,
    name: item.name,
    size: item.bytes,
    digest: `sha256:${crypto.createHash("sha256").update(fs.readFileSync(item.path)).digest("hex")}`,
  }));
  await assert.doesNotReject(publication.compareAssets(expected, actual));
  await assert.rejects(publication.compareAssets(expected, actual.slice(1)), /missing=/);
  await assert.rejects(publication.compareAssets(expected, [...actual, { name: "extra.bin", size: 1 }]), /unexpected=/);
  await assert.rejects(publication.compareAssets(expected, actual.map((item, index) => index ? item : { ...item, size: item.size + 1 })), /size mismatch/);
  await assert.rejects(publication.compareAssets(expected, actual.map((item, index) => index ? item : { ...item, digest: "sha256:bad" })), /digest mismatch/);
  await assert.rejects(publication.compareAssets(expected, actual.map((item, index) => index ? item : { ...item, digest: undefined })), /digest missing/);
  fs.unlinkSync(expected.at(-1).path);
  assert.throws(() => publication.collectExpectedAssets(root, "V1.2.3"), /Expected release asset is missing/);
  fs.rmSync(root, { recursive: true, force: true });
});

test("publication verifies the source archive, sidecars and commit before drafting", async () => {
  const tag = "V1.2.3";
  const root = makePackage(tag);
  try {
    const sbom = path.join(root, "sbom", `Loom-${tag}.cdx.json`);
    const archivePaths = publication.collectExpectedAssets(root, tag)
      .filter(({ name }) => !name.endsWith(".sha256")).map(({ path: file }) => file);
    const subjects = [...archivePaths, sbom].map((file) => {
      const bytes = fs.readFileSync(file);
      const name = path.basename(file);
      const sha256 = crypto.createHash("sha256").update(bytes).digest("hex");
      if (file !== sbom) fs.writeFileSync(`${file}.sha256`, `${sha256}  ${name}\n`);
      return { name, bytes: bytes.length, sha256 };
    });
    const manifest = path.join(root, "release-inputs.json");
    const receipt = { schemaVersion: 1, tag, loomCommit: sourceCommit, neuroCommit: tagObject, subjects };
    fs.writeFileSync(manifest, JSON.stringify(receipt));
    await publication.verifyReleaseInputs(root, tag, sourceCommit);
    await assert.rejects(publication.verifyReleaseInputs(root, tag, tagObject), /exact build and source commit/);
    fs.writeFileSync(manifest, " ".repeat(64 * 1024 + 1));
    await assert.rejects(publication.verifyReleaseInputs(root, tag, sourceCommit), /Oversized release input/);
    fs.writeFileSync(manifest, JSON.stringify(receipt));
    const source = archivePaths.find((file) => file.endsWith(".tar.gz"));
    fs.writeFileSync(`${source}.sha256`, "replaced sidecar");
    await assert.rejects(publication.verifyReleaseInputs(root, tag, sourceCommit), /sidecar mismatch/);
    fs.appendFileSync(source, "replaced source");
    await assert.rejects(publication.verifyReleaseInputs(root, tag, sourceCommit), /subject mismatch/);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("publication refuses an existing draft or published release", async () => {
  for (const draft of [true, false]) {
    const github = {
      paginate: async () => [{ tag_name: "V1.2.3", draft, html_url: "https://example.invalid/release" }],
      rest: { repos: { listReleases() {} } },
    };
    await assert.rejects(
      publication.assertReleaseAbsent({ github, owner: "owner", repo: "repo", tag: "V1.2.3" }),
      new RegExp(draft ? "draft" : "published"),
    );
  }
});

test("verified draft publishes only after exact asset comparison and tag verification", async (t) => {
  const root = makePackage("V1.2.3");
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const expected = publication.collectExpectedAssets(root, "V1.2.3");
  const assets = expected.map((item, id) => ({
    id, name: item.name, size: item.bytes,
    digest: `sha256:${crypto.createHash("sha256").update(fs.readFileSync(item.path)).digest("hex")}`,
  }));
  const updates = [];
  const github = {
    paginate: async () => assets,
    rest: { git: gitRef(), repos: {
      getRelease: async () => ({ data: { draft: true, tag_name: "V1.2.3" } }),
      listReleaseAssets() {},
      updateRelease: async (update) => { updates.push(update); },
    } },
  };
  const args = { github, owner: "owner", repo: "repo", releaseId: "42", tag: "V1.2.3", sourceCommit, packageDirectory: root };
  const valid = assets[0];
  assets[0] = { ...valid, digest: `sha256:${"0".repeat(64)}` };
  await assert.rejects(publication.publishVerifiedDraft(args), {
    message: `GitHub draft asset digest mismatch: ${valid.name}`,
  });
  assert.deepEqual(updates, []);
  assets[0] = valid;
  github.rest.git = gitRef("c".repeat(40));
  await assert.rejects(publication.publishVerifiedDraft(args), /tag moved/);
  assert.deepEqual(updates, []);
  github.rest.git = gitRef();
  await publication.publishVerifiedDraft(args);
  assert.deepEqual(updates, [{ owner: "owner", repo: "repo", release_id: 42, draft: false, make_latest: "legacy" }]);
});

test("release recovery retries only the first transient-boundary failure", () => {
  const jobs = [{ name: "release", html_url: "https://example.invalid/job", steps: [{ name: "Setup Rust", conclusion: "failure" }] }];
  assert.equal(recovery.retryDecision({ conclusion: "failure", run_attempt: 1 }, jobs).retry, true);
  assert.equal(recovery.retryDecision({ conclusion: "failure", run_attempt: 2 }, jobs).retry, false);
  const buildJobs = [{ name: "release", steps: [{ name: "Build standalone Loom release", conclusion: "failure" }] }];
  assert.equal(recovery.retryDecision({ conclusion: "failure", run_attempt: 1 }, buildJobs).retry, false);
  assert.equal(recovery.retryDecision({ conclusion: "timed_out", run_attempt: 1 }, jobs).retry, false);
});

test("release validation never opens or closes incidents and never reruns a job", async () => {
  for (const conclusion of ["success", "failure", "cancelled"]) {
    for (const display_title of ["Validate Loom release inputs (no publication)", "Release Tag"]) {
      await recovery.run({
        github: new Proxy({}, { get: (_, member) => assert.fail(`unexpected GitHub API access: ${String(member)}`) }),
        context: {
          repo: { owner: "fixture", repo: "fixture" },
          payload: { workflow_run: { id: 17, event: "workflow_dispatch", display_title, conclusion } },
        },
        core: { info: () => {} },
      });
    }
  }
});

test("tag pushes and explicit manual publication retain release incident handling", async () => {
  for (const event of ["push", "workflow_dispatch"]) {
    let queries = 0;
    await recovery.run({
      github: {
        paginate: async () => { queries += 1; return []; },
        rest: { issues: { listForRepo() {} } },
      },
      context: {
        repo: { owner: "fixture", repo: "fixture" },
        payload: { workflow_run: { id: 17, event, display_title: "Publish Loom release", conclusion: "success" } },
      },
      core: { info: () => {} },
    });
    assert.equal(queries, 1, event);
  }
});
