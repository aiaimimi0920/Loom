const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");

function assertTag(tag) {
  if (typeof tag !== "string" || !/^V\d+\.\d+\.\d+$/.test(tag) || tag !== tag.trim()) {
    throw new Error(`Release tag must match Vx.y.z: ${tag}`);
  }
}

function readProductTag(repo) {
  const jsonVersion = (file) => JSON.parse(fs.readFileSync(path.join(repo, file), "utf8")).version;
  const cargoVersion = (file) => fs.readFileSync(path.join(repo, file), "utf8")
    .match(/^version = "([^"]+)"\r?$/m)?.[1];
  const versions = [
    jsonVersion("apps/desktop/package.json"),
    jsonVersion("apps/desktop/src-tauri/tauri.conf.json"),
    cargoVersion("Cargo.toml"),
    cargoVersion("apps/desktop/src-tauri/Cargo.toml"),
  ];
  if (!versions.every((version) => version === versions[0])) throw new Error("Loom product versions disagree.");
  const tag = `V${versions[0]}`;
  assertTag(tag);
  return tag;
}

async function resolveReleaseTag({ github, owner, repo, tag, eventSha }) {
  assertTag(tag);
  const { data: ref } = await github.rest.git.getRef({ owner, repo, ref: `tags/${tag}` });
  if (ref.ref !== `refs/tags/${tag}`) throw new Error("Release ref is not the requested tag.");
  let object = ref.object;
  const tagSha = object?.sha;
  for (let depth = 0; depth < 8; depth += 1) {
    if (typeof object?.sha !== "string" || !/^[0-9a-f]{40}$/.test(object.sha)) break;
    if (object.type === "commit") {
      if (eventSha !== undefined && eventSha !== tagSha && eventSha !== object.sha) {
        throw new Error("Release tag differs from the workflow event commit.");
      }
      return object.sha;
    }
    if (object.type !== "tag") break;
    const { data } = await github.rest.git.getTag({ owner, repo, tag_sha: object.sha });
    object = data.object;
  }
  throw new Error("Release tag must resolve to a commit.");
}

function fileRecord(filePath) {
  const stat = fs.lstatSync(filePath, { throwIfNoEntry: false });
  if (!stat?.isFile()) throw new Error(`Expected release asset is missing or not a regular file: ${filePath}`);
  return { name: path.basename(filePath), path: filePath, bytes: stat.size };
}

async function withOpenFile(filePath, read) {
  const { O_RDONLY, O_NOFOLLOW, O_NONBLOCK } = fs.constants;
  const file = await fs.promises.open(filePath, O_RDONLY | (O_NOFOLLOW ?? 0) | (O_NONBLOCK ?? 0));
  try {
    const stat = await file.stat();
    if (!stat.isFile()) throw new Error(`Release input is not a regular file: ${filePath}`);
    return await read(file, stat);
  } finally {
    await file.close();
  }
}

async function readSmallFile(filePath, limit) {
  return withOpenFile(filePath, async (file, stat) => {
    if (stat.size > limit) throw new Error(`Oversized release input: ${filePath}`);
    const buffer = Buffer.alloc(stat.size + 1);
    let length = 0;
    while (length < buffer.length) {
      const { bytesRead } = await file.read(buffer, length, buffer.length - length, length);
      if (bytesRead === 0) break;
      length += bytesRead;
    }
    if (length !== stat.size) throw new Error(`Release input changed while reading: ${filePath}`);
    return buffer.toString("utf8", 0, length);
  });
}

async function sha256File(filePath, expectedSize) {
  return withOpenFile(filePath, async (file, stat) => {
    if (stat.size !== expectedSize) throw new Error(`Release input size changed: ${filePath}`);
    const hash = crypto.createHash("sha256");
    let length = 0;
    for await (const chunk of file.createReadStream({ autoClose: false, end: expectedSize })) {
      hash.update(chunk);
      length += chunk.length;
    }
    if (length !== expectedSize) throw new Error(`Release input changed while hashing: ${filePath}`);
    return hash.digest("hex");
  });
}

function collectExpectedAssets(packageDirectory, tag) {
  assertTag(tag);
  const packageRoot = path.resolve(packageDirectory);
  const packageNames = [
    `Loom-${tag}-windows-x64.zip`,
    `Loom-${tag}-windows-x64.zip.sha256`,
    `Loom-Plugin-SDK-${tag}-windows-x64.zip`,
    `Loom-Plugin-SDK-${tag}-windows-x64.zip.sha256`,
    `Loom-${tag}-corresponding-source.tar.gz`,
    `Loom-${tag}-corresponding-source.tar.gz.sha256`,
  ];
  return packageNames.map((name) => fileRecord(path.join(packageRoot, "packages", name)));
}

async function verifyReleaseInputs(packageDirectory, tag, commit) {
  const receipts = path.join(packageDirectory, "release-inputs.json");
  const receipt = JSON.parse(await readSmallFile(receipts, 64 * 1024));
  if (receipt.schemaVersion !== 1 || receipt.tag !== tag || receipt.loomCommit !== commit ||
      !/^[0-9a-f]{40}$/.test(receipt.neuroCommit ?? "") || !Array.isArray(receipt.subjects)) {
    throw new Error("Release inputs are not bound to the exact build and source commit.");
  }
  const assets = collectExpectedAssets(packageDirectory, tag);
  const archives = assets.filter(({ name }) => !name.endsWith(".sha256"));
  const sbom = path.join(packageDirectory, "sbom", `Loom-${tag}.cdx.json`);
  const subjects = [...archives, fileRecord(sbom)];
  if (receipt.subjects.length !== subjects.length) throw new Error("Unexpected release input subject count.");
  for (const record of subjects) {
    const matches = receipt.subjects.filter(({ name }) => name === record.name);
    const sha256 = await sha256File(record.path, record.bytes);
    if (matches.length !== 1 || matches[0].bytes !== record.bytes || matches[0].sha256 !== sha256) {
      throw new Error(`Release input subject mismatch: ${record.name}`);
    }
    if (record.path === sbom) continue;
    const sidecar = assets.find(({ name }) => name === `${record.name}.sha256`);
    if (!sidecar || (await readSmallFile(sidecar.path, 1024)).trim() !== `${sha256}  ${record.name}`) {
      throw new Error(`Release input sidecar mismatch: ${record.name}`);
    }
  }
}

async function compareAssets(expected, actual) {
  const actualByName = new Map();
  for (const asset of actual) {
    if (actualByName.has(asset.name)) {
      throw new Error(`GitHub draft contains duplicate asset name: ${asset.name}`);
    }
    actualByName.set(asset.name, asset);
  }
  const expectedNames = new Set(expected.map((asset) => asset.name));
  const unexpected = actual.filter((asset) => !expectedNames.has(asset.name)).map((asset) => asset.name);
  const missing = expected.filter((asset) => !actualByName.has(asset.name)).map((asset) => asset.name);
  if (missing.length || unexpected.length) {
    throw new Error(`GitHub draft asset set mismatch. missing=${missing.join(",") || "none"} unexpected=${unexpected.join(",") || "none"}`);
  }
  for (const record of expected) {
    const asset = actualByName.get(record.name);
    if (Number(asset.size) !== record.bytes) {
      throw new Error(`GitHub draft asset size mismatch: ${record.name}`);
    }
    const sha256 = await sha256File(record.path, record.bytes);
    if (!asset.digest) throw new Error(`GitHub draft asset digest missing: ${record.name}`);
    if (asset.digest !== `sha256:${sha256}`) throw new Error(`GitHub draft asset digest mismatch: ${record.name}`);
  }
}

async function assertReleaseAbsent({ github, owner, repo, tag }) {
  assertTag(tag);
  const releases = await github.paginate(github.rest.repos.listReleases, { owner, repo, per_page: 100 });
  const existing = releases.find((release) => release.tag_name === tag);
  if (existing) {
    const state = existing.draft ? "draft" : "published";
    throw new Error(`Release ${tag} already exists in ${state} state: ${existing.html_url}`);
  }
}

async function publishVerifiedDraft({ github, owner, repo, releaseId, tag, sourceCommit, packageDirectory }) {
  assertTag(tag);
  const id = Number(releaseId);
  if (!Number.isSafeInteger(id) || id <= 0) {
    throw new Error(`Draft release ID is invalid: ${releaseId}`);
  }
  const { data: release } = await github.rest.repos.getRelease({ owner, repo, release_id: id });
  if (!release.draft || release.tag_name !== tag) {
    throw new Error(`Release ${id} is not the expected unpublished draft for ${tag}.`);
  }
  const actual = await github.paginate(github.rest.repos.listReleaseAssets, {
    owner,
    repo,
    release_id: id,
    per_page: 100,
  });
  await compareAssets(collectExpectedAssets(packageDirectory, tag), actual);
  if (await resolveReleaseTag({ github, owner, repo, tag }) !== sourceCommit) {
    throw new Error("Release tag moved after dependency scan and build.");
  }
  return github.rest.repos.updateRelease({
    owner,
    repo,
    release_id: id,
    draft: false,
    make_latest: "legacy",
  });
}

async function deleteFailedDraft({ github, owner, repo, releaseId, tag }) {
  const id = Number(releaseId);
  if (!Number.isSafeInteger(id) || id <= 0) return false;
  const { data: release } = await github.rest.repos.getRelease({ owner, repo, release_id: id });
  if (!release.draft || release.tag_name !== tag) return false;
  await github.rest.repos.deleteRelease({ owner, repo, release_id: id });
  return true;
}

module.exports = {
  assertReleaseAbsent,
  collectExpectedAssets,
  compareAssets,
  deleteFailedDraft,
  publishVerifiedDraft,
  readProductTag,
  resolveReleaseTag,
  verifyReleaseInputs,
};
