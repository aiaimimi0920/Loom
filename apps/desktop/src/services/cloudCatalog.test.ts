import assert from "node:assert/strict";
import test from "node:test";
import { fetchCloudArtCatalog, fetchCloudMcpCatalog, parseCloudPublicationPage } from "./cloudCatalog.ts";
import { installCloudPackage } from "./cloudPackageInstall.ts";

const art = { id: "publication-art", title: "Color Transfer", label: "0.1.5", kind: "art",
  size: 18670, sha256: "a".repeat(64), policy: "loom-art-zip-format-v1" };

test("Art store reads AssetLibrary and preserves exact publication bindings without calling legacy store", async (context) => {
  const previous = globalThis.fetch;
  context.after(() => { globalThis.fetch = previous; });
  const calls: string[] = [];
  globalThis.fetch = async (url, options) => {
    calls.push(String(url));
    if (String(url).endsWith("/catalog")) {
      assert.deepEqual(JSON.parse(String(options?.body)), { after: "cursor" });
      return Response.json({ items: [art, { ...art, id: "other", kind: "mcp" }], nextAfter: "next" });
    }
    assert.deepEqual(JSON.parse(String(options?.body)), { publicationId: art.id, kind: "art", sha256: art.sha256 });
    return Response.json({ download: { publicationId: art.id, path: "fixture.zip", size: art.size, sha256: art.sha256 }, installation: {} });
  };
  const result = await fetchCloudArtCatalog("http://127.0.0.1:8765", "cursor");
  assert.equal(result.arts.length, 1);
  assert.equal(result.nextAfter, "next");
  assert.equal(result.arts[0].official, undefined);
  assert.equal(result.arts[0].framework, undefined);
  assert.equal(result.arts[0].latestVersion, "0.1.5");
  await installCloudPackage("http://127.0.0.1:8765", result.arts[0].publication);
  assert.deepEqual(calls.map((url) => new URL(url).pathname), ["/v1/asset-library/catalog", "/v1/asset-library/install"]);
});

test("only large application policy exceeds default budget while malformed pagination and digests fail", () => {
  const large = { ...art, kind: "application", policy: "application-large-zip-format-v1", size: 80_166_238 };
  assert.equal(parseCloudPublicationPage({ items: [large], nextAfter: null }).items.length, 1);
  for (const bad of [{ ...large, kind: "art" }, { ...large, policy: "application-zip-format-v1" },
    { ...large, size: 96_000_001 }, { ...art, sha256: "bad" }, null])
    assert.throws(() => parseCloudPublicationPage({ items: [bad], nextAfter: null }), /response_invalid/);
  assert.throws(() => parseCloudPublicationPage({ items: [], nextAfter: 1 }), /response_invalid/);
});

test("pages without Art entries retain next cursor and network failures never masquerade as an empty catalog", async (context) => {
  const previous = globalThis.fetch;
  context.after(() => { globalThis.fetch = previous; });
  globalThis.fetch = async () => Response.json({ items: [{ ...art, kind: "mcp" }], nextAfter: "next" });
  assert.deepEqual(await fetchCloudArtCatalog("http://127.0.0.1:8765"), { arts: [], nextAfter: "next" });
  globalThis.fetch = async () => { throw new Error("offline"); };
  await assert.rejects(fetchCloudArtCatalog("http://127.0.0.1:8765"));
});

test("maps Trove Art metadata but requires the catalog's approval for the official badge", async (context) => {
  const previous = globalThis.fetch;
  context.after(() => { globalThis.fetch = previous; });
  const richArt = {
    ...art,
    official: true,
    resourceId: "a66802da-1770-4e25-977d-5f3553ed72e6",
    loomPackage: {
      packageId: "color-transfer",
      qualifiedId: "neuro.official/color-transfer",
      name: "Color Transfer",
      version: "0.1.5",
      description: "OkLab LUT shader color transfer",
      publisherId: "neuro.official",
      publisherName: "Neuro",
      framework: "process",
      transport: null,
      tools: [],
      signed: true,
    },
  };
  globalThis.fetch = async (_url, options) => {
    const body = JSON.parse(String(options?.body));
    assert.deepEqual(body, { after: "", section: "loom", kind: "art", latest: true });
    return Response.json({ items: [
      richArt,
      { ...richArt, id: "declared-only", official: undefined },
      { ...richArt, id: "unsigned", loomPackage: { ...richArt.loomPackage, signed: false } },
      { ...richArt, id: "other-publisher", loomPackage: {
        ...richArt.loomPackage,
        qualifiedId: "publisher.test/color-transfer",
        publisherId: "publisher.test",
      } },
    ], nextAfter: null });
  };
  const result = await fetchCloudArtCatalog("http://127.0.0.1:8765", "", {
    section: "loom",
    kind: "art",
    latest: true,
  });
  assert.equal(result.arts.length, 4);
  assert.equal(result.arts[0].id, "color-transfer");
  assert.equal(result.arts[0].qualifiedId, "neuro.official/color-transfer");
  assert.equal(result.arts[0].framework, "process");
  assert.equal(result.arts[0].official, true);
  assert.equal(result.arts[0].description, "OkLab LUT shader color transfer");
  assert.equal(result.arts[1].official, undefined);
  assert.equal(result.arts[2].official, undefined);
  assert.equal(result.arts[3].official, undefined);
});

test("maps a Trove MCP card to its exact publication and transport", async (context) => {
  const previous = globalThis.fetch;
  context.after(() => { globalThis.fetch = previous; });
  const publication = {
    ...art, id: "publication-mcp", title: "Search", kind: "mcp", policy: "loom-mcp-zip-format-v1",
    loomPackage: {
      packageId: "search", qualifiedId: "publisher.test/search", name: "Search", version: "0.2.1",
      description: "", framework: null,
      publisherId: "publisher.test", publisherName: "Publisher", transport: "streamable-http",
      tools: ["lookup"], signed: true,
    },
  };
  globalThis.fetch = async (url, options) => {
    assert.equal(new URL(String(url)).pathname, "/v1/asset-library/catalog");
    assert.deepEqual(JSON.parse(String(options?.body)), { after: "cursor", section: "loom", kind: "mcp", latest: true });
    return Response.json({ items: [art, publication], nextAfter: "next" });
  };
  const { servers: [server, ...rest], nextAfter } = await fetchCloudMcpCatalog("http://127.0.0.1:8765", "cursor");
  assert.equal(nextAfter, "next");
  assert.deepEqual(rest, []);
  assert.equal(server.id, "publisher.test/search");
  assert.equal(server.transport, "streamable-http");
  assert.equal(server.description, "Tools: lookup");
  assert.deepEqual(server.cloudPublication, publication);
  assert.deepEqual(server.installSource, { registry: "remote", packageName: "publisher.test/search", version: "0.2.1" });
  assert.equal(server.installOptions?.[0].id, "trove:publication-mcp");
});
