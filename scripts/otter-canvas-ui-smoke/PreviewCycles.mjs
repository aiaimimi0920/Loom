// The cwd, CDP and session all belong to one explicitly isolated smoke run.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const canvas = '[data-testid="otter-canvas-thumbnail"]';

export function waitForDecodedPreviews(client, waitFor, fixture) {
  // Only the fixed DOM read crosses CDP. Compare the local fixture in Node, never in the page.
  return waitFor(client, `(() => {
    if (document.hidden) return null;
    return Array.from(document.querySelectorAll('${canvas} [data-node-id]'), node => {
      const img = node.querySelector("img");
      return [node.dataset.nodeId, {
        hasImage: Boolean(img),
        complete: Boolean(img?.complete),
        width: img?.naturalWidth,
        height: img?.naturalHeight,
        failed: node.textContent.includes("HD fixture failed"),
      }];
    });
  })()`, 60000, (snapshot) => {
    if (!snapshot) return false;
    const nodes = new Map(snapshot);
    return fixture.every(({ id, width, height, failed }) => {
      const node = nodes.get(id);
      return failed ? node?.failed && !node.hasImage :
        node?.complete && node.width === width && node.height === height;
    });
  });
}

export async function measurePreviewCycles(client, waitFor, mode) {
  assert.ok(["Baseline", "Verify"].includes(mode));
  const fixture = JSON.parse(await fs.readFile("hd-images.json", "utf8"));
  assert.equal(new Set(fixture.map(x => x.sha256)).size, 12);
  const sessionDir = path.resolve("appdata/com.yamiyu.hook");
  const phases = [];
  const mark = (name, data = {}) => phases.push({ name, time: Date.now(), ...data });
  const previewReads = () => client.evaluate(`performance.getEntriesByType("resource").filter(e =>
    e.name.startsWith("http://ipc.localhost/read_otter_canvas_preview") ||
    e.name.startsWith("https://ipc.localhost/read_otter_canvas_preview")).length`);
  const click = async selector => {
    await waitFor(client, `!document.hidden && Boolean(document.querySelector(${JSON.stringify(selector)}))`);
    await client.evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
  };
  await click('[data-testid="nav-otter-bridge"]');
  await waitFor(client, `Boolean(document.querySelector('${canvas} .otter-canvas-placeholder'))`);
  await client.evaluate("performance.setResourceTimingBufferSize(4000)");
  mark("empty");
  await delay(4000);
  for (let i = 1; i <= 3; i++) {
    const before = await previewReads();
    mark(`load-${i}`);
    if (i === 1) {
      // Atomic replacement avoids observing a half-written session.
      await fs.rename(path.join(sessionDir, "hd-session.json"), path.join(sessionDir, "session.json"));
    } else {
      await click('[data-testid="nav-otter-bridge"]');
    }
    await waitForDecodedPreviews(client, waitFor, fixture);
    const schemes = await client.evaluate(`Array.from(document.querySelectorAll('${canvas} img'), img =>
      img.matches('[src^="blob:"]') ? "blob" : img.matches('[src^="data:"]') ? "data" : "other")`);
    assert.equal(schemes.length, fixture.filter(x => !x.failed).length);
    mark(`loaded-${i}`, { schemes });
    await delay(7000);
    const reads = await previewReads() - before;
    if (mode === "Verify") {
      assert.ok(schemes.every(s => s === "blob"), "Native previews did not use owned binary image URLs");
      assert.equal(reads, schemes.length, "Expected one real native preview request per displayed image");
      await client.evaluate(`(window.__loomFormerPreviews ??= []).push(...Array.from(document.querySelectorAll('${canvas} img'), img => img.src))`);
    }
    mark(`leave-${i}`, { reads });
    await click(".rail-utility-nav .rail-item");
    await waitFor(client, `!document.hidden && !document.querySelector('${canvas}') && Boolean(document.querySelector('[data-setting-id]'))`);
    mark(`away-${i}`);
    await delay(i === 3 ? 25000 : 10000);
  }
  mark("end");
  if (mode === "Verify") {
    // Positive control and revocation checks run after resource sampling. Keep URL strings, not Blobs.
    await click('[data-testid="nav-otter-bridge"]');
    await waitFor(client, `document.querySelector('${canvas} img')?.naturalWidth > 0`);
    const lifetime = await client.evaluate(`(async () => {
      const live = await fetch(document.querySelector('${canvas} img').src);
      await live.body?.cancel();
      const expired = window.__loomFormerPreviews;
      const revoked = await Promise.all(expired.map(url => fetch(url).then(() => false, () => true)));
      return { live: live.ok, revoked: revoked.filter(Boolean).length };
    })()`);
    assert.deepEqual(lifetime, { live: true, revoked: 24 });
    await click(".rail-utility-nav .rail-item");
  }
  await fs.writeFile("hd-phases.json", JSON.stringify(phases, null, 2));
}
