// npm run test:account-browser -- canvas-previews. Count simulated native responses,
// not browser cache hits or GPU memory. Use a real PNG and a fresh buffer per read.
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { OtterCanvasNodeLayer } from "../src/components/otter/OtterCanvasNode";
import { viewportLayout } from "../src/services/otterCanvas/layout";
import { sceneWindow } from "../src/services/otterCanvas/sceneWindow";
import { canvasGrid } from "./canvas-grid";
import "../src/styles/otter-canvas-surface.css";

async function run() {
  const png = await (await fetch(new URL("../src-tauri/icons/128x128@2x.png", import.meta.url))).arrayBuffer();
  const { scene } = canvasGrid();
  scene.nodes.forEach((node, i) => {
    if (i < 32 || i >= 9 * 32 || i % 16 < 1 || i % 16 > 4) return;
    node.previewAvailable = true;
    node.previewUrl = `/v1/hook-bridge/canvas/nodes/${node.id}/preview?target=desk&v=0123456789abcdef`;
  });
  const host = document.getElementById("root")!;
  host.style.cssText = "position:relative;width:800px;height:520px;overflow:hidden";
  const root = createRoot(host);
  let checks = 0;
  let highlighted = new class extends Set<string> {
    has(id: string) { checks++; return super.has(id); }
  }([scene.nodes[33].id]);
  const select = () => {};
  const view = { scale: 1, offsetX: -2400, offsetY: -1600 };
  const layout = viewportLayout(scene, view);
  const reads: string[] = [];
  let corrupt = false;
  Reflect.set(window, "isTauri", true);
  Reflect.set(window, "__TAURI_INTERNALS__", {
    invoke: async (command: string, { path }: { path: string }) => {
      if (command !== "read_otter_canvas_preview") throw Error(`Unexpected command: ${command}`);
      reads.push(path);
      if (corrupt && path.includes("/pin-33/")) return new ArrayBuffer(4);
      return png.slice(0);
    },
  });
  function render(x: number, snapshot = scene, baseUrl = "/first") {
    flushSync(() => root.render(
      <div className="otter-canvas-scene" style={{ transform: `translate(${-x}px, -200px)` }}>
        <OtterCanvasNodeLayer snapshot={snapshot} layout={snapshot === scene ? layout : viewportLayout(snapshot, view)}
          large={true} clip={sceneWindow(null, x, 200, 800, 520)}
          surfaceWidth={800} surfaceHeight={520} selectedNodeId={highlighted.values().next().value ?? null} highlighted={highlighted}
          baseUrl={baseUrl} hasNodes={true} onSelect={select} />
      </div>,
    ));
  }
  async function show(x: number, snapshot = scene, baseUrl = "/first") {
    render(x, snapshot, baseUrl);
    const end = performance.now() + 3000;
    while (performance.now() < end) {
      const images = [...host.querySelectorAll("img")];
      const expected = corrupt && x === 0 ? 31 : 32;
      if (images.length === expected && images.every(img => img.complete && img.naturalWidth === 256)) {
        await new Promise(requestAnimationFrame);
        return images[0].src;
      }
      await new Promise(requestAnimationFrame);
    }
    throw Error(`Missing PNGs after ${reads.length} reads, ${host.querySelectorAll("img").length} images`);
  }
  try {
    const first = await show(0);
    const button = host.querySelector<HTMLButtonElement>("[data-node-id='pin-33']")!;
    button.focus({ preventScroll: true });
    // Recenter the overscan window without changing which PNGs are in range.
    const samples: number[] = [];
    checks = 0;
    for (let i = 0; i < 40; i++) {
      const start = performance.now();
      render(i % 2 ? 0 : 150);
      if (i >= 5) samples.push(performance.now() - start);
    }
    const pan = samples.sort((a, b) => a - b)[17].toFixed(3);
    const visits = checks, stableReads = reads.length;
    if (visits) throw Error(`Unchanged preview windows revisited ${visits} button selections`);
    if (button.querySelector("img")?.src !== first || stableReads !== 32 || button.getAttribute("aria-pressed") !== "true") {
      throw Error("Stable preview pan changed selection or replaced a loaded image");
    }
    const image = button.querySelector("img");
    for (const index of [34, 33]) {
      highlighted = new Set([scene.nodes[index].id]);
      render(0);
      if (button.getAttribute("aria-pressed") !== String(index === 33) || document.activeElement !== button ||
          button.querySelector("img") !== image || image?.src !== first || reads.length !== stableReads) {
        throw Error("Selection switched focus, reloaded a PNG or replaced a preview");
      }
    }
    for (let i = 1; i < 8; i++) {
      const url = await show(i % 2 ? 2400 : 0);
      if (url === first || document.activeElement !== button) throw Error("Stale URL or lost focus");
      if (i === 1 && await fetch(first).then(() => true, () => false)) throw Error("Offscreen URL not revoked");
    }
    const count = reads.length;
    if (count !== 64 || new Set(reads).size !== 64) throw Error(`Expected one read per PNG, got ${count}`);
    const next = structuredClone(scene);
    await show(0, next);
    await show(2400, next);
    if (reads.length !== count + 64) throw Error("Reused images across snapshots");
    await show(0, next, "/second");
    if (reads.length !== count + 96) throw Error("Reused images across daemons");
    let brokenUrl = "";
    host.addEventListener("error", event => {
      if (event.target instanceof HTMLImageElement) brokenUrl = event.target.src;
    }, { capture: true, once: true });
    corrupt = true;
    await show(0, scene, "/third");
    if (!brokenUrl || await fetch(brokenUrl).then(() => true, () => false)) throw Error("Failed image retained its URL");
    corrupt = false;
    await show(2400, scene, "/third");
    const beforeRetry = reads.length;
    await show(0, scene, "/third");
    if (reads.length !== beforeRetry + 1 || !reads.at(-1)?.includes("/pin-33/")) throw Error("Expected only the failed image to retry");
    // Shift the mode string and swap two keys while changing windows. Both
    // stationary and reordered buttons must use their own new preview mode.
    const fewer = structuredClone(scene);
    fewer.nodes[33].previewAvailable = false;
    fewer.nodes[33].previewUrl = null;
    [fewer.nodes[50], fewer.nodes[66]] = [fewer.nodes[66], fewer.nodes[50]];
    const visible = (i: number) => !!host.querySelector(`[data-node-id='pin-${i}'] img`);
    await show(2400, fewer, "/third");
    if (document.activeElement !== button || button.querySelector("img") ||
        !visible(49) || !visible(50) || visible(65) || visible(66)) {
      throw Error("Removing a preview shifted the visible images or lost keyboard focus");
    }
    await show(0, scene, "/third");
    if (!button.querySelector("img") || document.activeElement !== button ||
        visible(49) || visible(50) || !visible(65) || !visible(66)) {
      throw Error("Restoring a preview did not restore the correct window");
    }
    return `PASS ${count} ${count * png.byteLength} ${visits} ${pan}`;
  } finally {
    root.unmount();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
    Reflect.deleteProperty(window, "isTauri");
  }
}

void run().then(finish, error => finish(String(error)));
function finish(body: string) { void fetch("/result", { method: "POST", body }); }
