// npm run test:account-browser -- canvas-rasters. Count intrinsic raster pixels,
// not physical process memory, browser decode scratch space or GPU allocations.
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { OtterCanvasNodeLayer } from "../src/components/otter/OtterCanvasNode";
import { viewportLayout } from "../src/services/otterCanvas/layout";
import { sceneWindow } from "../src/services/otterCanvas/sceneWindow";
import { canvasGrid } from "./canvas-grid";
import "../src/styles/otter-canvas-surface.css";

async function fixture() {
  const canvas = document.createElement("canvas");
  canvas.width = 2048;
  canvas.height = 1024;
  const ctx = canvas.getContext("2d")!;
  ctx.fillStyle = "#f00000";
  ctx.fillRect(0, 0, 1024, 1024);
  ctx.fillStyle = "#0000ff80";
  ctx.fillRect(1024, 0, 1024, 1024);
  const png = await new Promise<Blob>(resolve => canvas.toBlob(blob => resolve(blob!)));
  return png.arrayBuffer();
}

async function until(check: () => boolean, message: string) {
  const end = performance.now() + 5000;
  while (!check()) {
    if (performance.now() >= end) throw Error(message);
    await new Promise(requestAnimationFrame);
  }
}

async function run() {
  const bytes = await fixture();
  const { scene } = canvasGrid();
  const count = 12;
  for (let i = 0; i < count; i++) {
    const node = scene.nodes[i];
    node.x = -2400 + (i % 4) * 160;
    node.y = -1600 + Math.floor(i / 4) * 90;
    // The first preview fits the small-placeholder bounds, but must still paint.
    node.width = i === 0 ? 120 : 144;
    node.height = node.width / 2;
    node.previewAvailable = true;
    node.previewUrl = `/v1/hook-bridge/canvas/nodes/${node.id}/preview?v=0123456789abcdef`;
  }
  const host = document.getElementById("root")!;
  host.style.cssText = "position:relative;width:800px;height:520px;overflow:hidden";
  const root = createRoot(host);
  let reads = 0;
  Reflect.set(window, "isTauri", true);
  Reflect.set(window, "__TAURI_INTERNALS__", {
    invoke: async (command: string) => {
      if (command !== "read_otter_canvas_preview") throw Error(command);
      reads++;
      return bytes.slice(0);
    },
  });
  const render = (scale: number, snapshot = scene) => {
    const layout = viewportLayout(snapshot, { scale, offsetX: -2400, offsetY: -1600 });
    flushSync(() => root.render(
      <div className="otter-canvas-scene">
        <OtterCanvasNodeLayer snapshot={snapshot} layout={layout} large={true} clip={sceneWindow(null, 0, 0, 2400, 1200)}
          surfaceWidth={800} surfaceHeight={520} selectedNodeId={null} highlighted={new Set()}
          baseUrl="/local" hasNodes={true} onSelect={() => {}} />
      </div>,
    ));
  };
  const images = () => [...host.querySelectorAll("img")];
  const canvases = () => [...host.querySelectorAll("canvas")];
  const full = () => !canvases().length && images().length === count && images().every(img => img.naturalWidth === 2048);
  const reduced = () => !images().length && canvases().length === count &&
    canvases().every(canvas => canvas.width === 256 && canvas.height === 128);
  const pixels = () => images().reduce((sum, img) => sum + img.naturalWidth * img.naturalHeight, 0) +
    [...host.querySelectorAll("canvas")].reduce((sum, canvas) => sum + canvas.width * canvas.height, 0);
  try {
    render(.25);
    await until(reduced, "Overview failed");
    const overview = pixels();
    const button = host.querySelector("button")!;
    const thumbnail = canvases()[0];
    if (!button.parentElement!.hasAttribute("data-compact") || button.title ||
        getComputedStyle(button).contentVisibility === "hidden" || !button.querySelector("canvas")?.checkVisibility()) {
      throw Error("Compact placeholders suppressed a real preview");
    }
    const sample = document.createElement("canvas").getContext("2d")!;
    sample.drawImage(thumbnail, 0, 0);
    const left = sample.getImageData(40, 64, 1, 1).data;
    const right = sample.getImageData(200, 64, 1, 1).data;
    if (left[0] < 235 || left[3] !== 255 || right[2] < 250 || Math.abs(right[3] - 128) > 1 ||
        getComputedStyle(thumbnail).objectFit !== "contain") throw Error("Thumbnail color, alpha or fit changed");
    button.focus({ preventScroll: true });
    render(.3);
    if (canvases()[0] !== thumbnail || !reduced()) throw Error("Small zoom replaced thumbnail");
    render(3);
    await until(full, "Detail failed");
    const detail = pixels();
    const originalUrl = images()[0].src;
    await until(() => !thumbnail.width && !thumbnail.height, "Detached canvas retained backing store");
    render(.25);
    await until(reduced, "Zoom out failed");
    if (await fetch(originalUrl).then(() => true, () => false)) throw Error("Full size URL retained after zoom out");
    const cropped = structuredClone(scene);
    cropped.nodes[0].minified = true;
    cropped.nodes[0].crop = { offsetXRatio: .25, offsetYRatio: .5, imageWidthRatio: 2, imageHeightRatio: 3 };
    render(.25, cropped);
    await until(() => canvases().length === count - 1 && images()[0]?.naturalWidth === 2048, "Crop lost full resolution");
    if (images()[0].style.left !== "-25%" || images()[0].style.height !== "300%") throw Error("Wrong crop position");
    render(.25);
    await until(reduced, "Returning from crop failed");
    if (document.activeElement !== button || reads !== count) throw Error("Zoom lost focus or repeated native reads");
    const decode = window.createImageBitmap;
    try {
      render(3);
      await until(full, "Could not restore originals");
      window.createImageBitmap = async () => { throw Error("Simulated unsupported resize"); };
      render(.25);
      await until(full, "Resize failure did not fall back to originals");
      if (reads !== count) throw Error("Fallback repeated native reads");
    } finally {
      window.createImageBitmap = decode;
    }
    return `PASS ${overview} ${detail} ${reads}`;
  } finally {
    root.unmount();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
    Reflect.deleteProperty(window, "isTauri");
  }
}

void run().then(finish, error => finish(String(error)));
function finish(body: string) { void fetch("/result", { method: "POST", body }); }
