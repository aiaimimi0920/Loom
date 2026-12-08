// Explicit Windows trial: use AssetLibrary's real Worker/D1/R2 and Loom's test-only loopback transport.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { pathToFileURL } from "node:url";

const [assetLibrary, bundle, testBinary, examples, stock, frameworks, trust] = process.argv.slice(2);
assert.ok(
  process.platform === "win32" &&
    process.argv.length === 9 &&
    [assetLibrary, bundle, testBinary, examples, stock, frameworks, trust].every(path.isAbsolute),
  "Usage: node Test-LoomOfficialArtStore.mjs <AssetLibraryRepo> <WorkerIndex> <DaemonTestExe> <ExamplesOut> <StockOut> <FrameworkOut> <TestTrustJson> (absolute paths)",
);
const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");
const { publishers } = JSON.parse(await readFile(trust, "utf8"));
const [testPublicKey] = publishers;
assert.equal(publishers.length, 1);
assert.equal(testPublicKey.publisherId, "neuro.official");
assert.equal(testPublicKey.revoked, false);
assert.match(testPublicKey.keyId, /^trial-only-/);

const libraryModule = (relative) => import(pathToFileURL(path.join(assetLibrary, relative)).href);
const [{ fixture }, { serveTrial }] = await Promise.all([
  libraryModule("tests/fixture.mjs"),
  libraryModule("scripts/trial/server.mjs"),
]);
process.env.ASSETLIBRARY_BUNDLE = bundle;
const store = await fixture();

async function publish(file, id, kind) {
  const bytes = await readFile(file);
  const sha256 = digest(bytes);
  const response = await store.mf.dispatchFetch("http://localhost/v1/loom/publish", {
    method: "POST",
    headers: {
      authorization: `Bearer ${await store.token("user:test-publisher")}`,
      "content-type": "application/zip",
      "idempotency-key": randomUUID(),
      "x-package-kind": kind,
      "x-package-sha256": sha256,
    },
    body: bytes,
  });
  const result = await response.json();
  assert.equal(response.status, 201, `${id}: ${JSON.stringify(result)}`);
  const qualifiedId = `neuro.official/${id}`;
  assert.equal(result.loomPackage.qualifiedId, qualifiedId);
  const query = new URLSearchParams({ kind, qualifiedId, limit: "20" });
  const catalog = await store.request("GET", `/v1/catalog/loom-packages?${query}`, undefined, {
    token: null,
  });
  assert.equal(catalog.status, 200);
  assert.equal(catalog.body.items.length, 1);
  const [row] = catalog.body.items;
  assert.equal(row.id, result.publicationId);
  assert.equal(row.sha256, sha256);
  assert.equal(row.loomPackage.version, result.loomPackage.version);
  return { kind, sha256, publicationId: row.id, qualifiedId, version: row.loomPackage.version };
}

async function runLoom(config) {
  await new Promise((resolve, reject) => {
    const child = spawn(
      testBinary,
      ["asset_library_official_art_candidate_trial", "--ignored", "--nocapture"],
      {
        env: { ...process.env, LOOM_OFFICIAL_ART_TRIAL: JSON.stringify(config) },
        timeout: 240_000,
        windowsHide: true,
        stdio: ["ignore", "pipe", "inherit"],
      },
    );
    let output = "";
    child.stdout.setEncoding("utf8").on("data", (chunk) => {
      output += chunk;
      process.stdout.write(chunk);
    });
    child.once("error", reject);
    child.once("close", (code) => {
      if (code !== 0 || !output.includes("1 passed")) {
        reject(new Error(`LOOM_OFFICIAL_ART_TRIAL_FAILED exit=${code}`));
      } else {
        resolve();
      }
    });
  });
}

let server;
try {
  const { frameworks: builtFrameworks } = JSON.parse(await readFile(path.join(frameworks, "summary.json"), "utf8"));
  const runtimeArtifacts = {};
  for (const id of ["process", "mcp", "cloud_api", "workflow"]) {
    const bytes = await readFile(path.join(frameworks, `${id}.zip`));
    const { version, sha256 } = builtFrameworks.find((entry) => entry.id === id);
    assert.equal(sha256, digest(bytes));
    runtimeArtifacts[id] = { version, sha256 };
    await store.bucket.put(`official-loom/frameworks/windows-x64/${id}.zip`, bytes);
    console.log(`TRIAL_FRAMEWORK ${id} ${sha256}`);
  }
  const stockRuntime = await readFile(path.join(stock, "stock-api.zip"));
  await store.bucket.put("official-loom/mcp-runtimes/windows-x64/stock-api/2.9.0.zip", stockRuntime);
  runtimeArtifacts["stock-api"] = { version: "2.9.0", sha256: digest(stockRuntime) };
  console.log(`TRIAL_STOCK_RUNTIME ${runtimeArtifacts["stock-api"].sha256}`);
  const imageSearchServer = "neuro-image-search";
  const mcp = await publish(
    path.join(examples, "mcp-servers", `${imageSearchServer}.zip`),
    imageSearchServer,
    "mcp",
  );
  console.log(`TRIAL_MCP ${mcp.qualifiedId} ${mcp.sha256}`);
  const selections = [];
  for (const id of [
    "custom-image-search",
    "custom-stock-monitor",
    "custom-1770146354922",
    "custom-1770131241684",
    "custom-remove-bg-cloud",
    "image-ab-compare",
  ]) {
    const directory = id === "custom-stock-monitor" ? stock : path.join(examples, "arts");
    const file = path.join(directory, `${id}.zip`);
    selections.push(await publish(file, id, "art"));
  }
  server = await serveTrial(store);
  assert.match(server.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  await runLoom({
    mode: "local-trial-only",
    origin: server.origin,
    token: await store.token("user:test-downloader"),
    selections,
    testPublicKey,
    runtimeReadback: {
      pin: { keyId: testPublicKey.keyId, publicKey: testPublicKey.publicKey },
      artifacts: runtimeArtifacts,
    },
  });
} finally {
  await server?.close();
  await store.dispose();
}
