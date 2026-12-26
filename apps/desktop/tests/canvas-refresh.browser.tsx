// npm run test:account-browser -- canvas-refresh. Measure React updates through DOM commit,
// not transport, snapshot decoding, browser paint or frame rate. Timings are informational.
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { OtterCanvasThumbnail } from "../src/components/otter/OtterCanvasThumbnail";
import { setLanguage } from "../src/i18n/index";
import { ioSnapshot } from "../src/services/otterCanvas.test-fixtures";
import "../src/styles/otter-canvas-controls.css";
import "../src/styles/otter-canvas-surface.css";

const network = window.fetch.bind(window);
window.fetch = async (input) => {
  if (String(input).endsWith("/workflows")) return Response.json({ workflows: [] });
  if (String(input).endsWith("/sources")) return Response.json({ devices: [], desktops: [] });
  throw Error(`Unexpected request: ${input}`);
};

async function checkPreview(render: (graph: ReturnType<typeof ioSnapshot>) => void) {
  // Exercise the native byte branch with a tiny valid GIF and real browser object URLs.
  const bytes = Uint8Array.from(atob("R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw=="), c => c.charCodeAt(0));
  const reads: string[] = [];
  const graph = ioSnapshot(["image"], []);
  graph.bounds = { x: 0, y: 0, width: 100, height: 100 };
  graph.nodes[0].previewAvailable = true;
  const show = (token: string) => {
    const next = structuredClone(graph);
    next.nodes[0].previewUrl = `/v1/hook-bridge/canvas/nodes/image/preview?v=${token}`;
    render(next);
  };
  const loaded = async (previous?: string) => {
    const end = performance.now() + 3000;
    while (performance.now() < end) {
      const img = document.querySelector<HTMLImageElement>(".otter-canvas-node img");
      if (img && img.src !== previous && img.naturalWidth === 1) return img.src;
      await new Promise(requestAnimationFrame);
    }
    throw Error(`Missing resolved preview after ${reads.length} reads`);
  };
  Reflect.set(window, "isTauri", true);
  Reflect.set(window, "__TAURI_INTERNALS__", {
    invoke: async (command: string, { path }: { path: string }) => {
      if (command !== "read_otter_canvas_preview") throw Error(`Unexpected command: ${command}`);
      reads.push(path);
      return bytes.buffer;
    },
  });
  try {
    show("a");
    const first = await loaded();
    show("a");
    if (document.querySelector<HTMLImageElement>(".otter-canvas-node img")?.src !== first) {
      throw Error("Unchanged preview was discarded");
    }
    const button = document.querySelector<HTMLButtonElement>(".otter-canvas-node")!;
    button.focus({ preventScroll: true });
    graph.nodes[0].minified = true;
    graph.nodes[0].crop = { offsetXRatio: .25, offsetYRatio: .5, imageWidthRatio: 2, imageHeightRatio: 3 };
    graph.nodes[0].opacity = .75;
    show("a");
    const crop = button.querySelector<HTMLImageElement>(".otter-canvas-node__crop")!;
    if (crop.src !== first || crop.style.left !== "-25%" || crop.style.top !== "-50%" ||
        crop.style.width !== "200%" || crop.style.height !== "300%" || crop.style.opacity !== "0.75") {
      throw Error("Changing crop lost or mispositioned a preview");
    }
    graph.nodes[0].minified = false;
    show("a");
    const normal = button.querySelector("img")!;
    if (normal.src !== first || normal.style.left || normal.style.width || getComputedStyle(normal).objectFit !== "contain") {
      throw Error("Returning to normal retained the previous crop");
    }
    show("b");
    if (document.querySelector(".otter-canvas-node img")) throw Error("Previous token still visible");
    const second = await loaded(first);
    if (reads.length !== 2 || !reads[0].endsWith("?v=a") || !reads[1].endsWith("?v=b")) {
      throw Error("Preview reads did not follow path changes");
    }
    render(graph);
    if (document.querySelector(".otter-canvas-node img") || document.activeElement !== button ||
        button.childElementCount || !button.textContent) throw Error("Preview removal lost focus or retained content");
    for (const url of [first, second]) {
      if (await network(url).then(() => true, () => false)) throw Error("Preview URL was not revoked");
    }
  } finally {
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
    Reflect.deleteProperty(window, "isTauri");
  }
}

async function run() {
  setLanguage("en");
  const ids = Array.from({ length: 256 }, (_, i) => `pin-${i}`);
  const scene = ioSnapshot(ids, ids.slice(1).map((id, i) => [ids[i], id]));
  scene.bounds = { x: 0, y: 0, width: 2400, height: 1600 };
  scene.nodes.forEach((node, i) => {
    node.x = (i % 16) * 150;
    node.y = Math.floor(i / 16) * 100;
    node.kind = "art";
  });
  const root = createRoot(document.getElementById("root")!);
  function render(snapshot: typeof scene) {
    flushSync(() => root.render(<LoomUiProvider><div style={{ width: 800, height: 600 }}>
      <OtterCanvasThumbnail snapshot={snapshot} baseUrl="/first" error={null} />
    </div></LoomUiProvider>));
  }
  render(scene);
  const toggle = [...document.querySelectorAll("button")].find(b => b.textContent?.trim() === "Minimap")!;
  flushSync(() => toggle.click());
  await new Promise(requestAnimationFrame);
  await new Promise(requestAnimationFrame);
  const node = document.querySelector<HTMLButtonElement>(".otter-canvas-node")!;
  const wire = document.querySelector(".otter-canvas-wire-group path")!;
  const line = document.querySelector(".otter-canvas-minimap line")!;
  const original = [node.style.left, wire.getAttribute("d"), line.getAttribute("x1")];
  const medians = [];
  for (const scenario of ["clone", "status", "move"]) {
    const samples = [];
    for (let i = 0; i < 50; i++) {
      const next = structuredClone(scene);
      if (scenario === "status" && i % 2) {
        next.nodes[0].status = "error";
        next.nodes[0].errorMessage = "failure detail";
      }
      if (scenario === "move" && i % 2) next.nodes[0].x += 40;
      const start = performance.now();
      render(next);
      if (i >= 9) samples.push(performance.now() - start);
      if (node.textContent?.includes("failure detail") !== (next.nodes[0].status === "error")) {
        throw Error("Stale node presentation");
      }
      const current = [node.style.left, wire.getAttribute("d"), line.getAttribute("x1")];
      if (current.some((value, index) => (value !== original[index]) !== (next.nodes[0].x !== 0))) {
        throw Error("Node, wire and minimap must move together");
      }
    }
    medians.push(samples.sort((a, b) => a - b)[20].toFixed(3));
  }
  // Daemon-supplied anchors can move without changing the node box or revision.
  const explicit = structuredClone(scene);
  // Keep room between the clamped badge margins even at the minimum viewport size.
  explicit.nodes[0].height = 480;
  explicit.nodes[0].outputPorts = [
    { id: "output_image", label: "Result", connected: true, point: { x: 80, y: 10 } },
  ];
  render(explicit);
  flushSync(() => node.click());
  const socket = document.querySelector(".otter-canvas-port--output .otter-canvas-port__socket")!;
  const firstY = socket.getAttribute("cy");
  const firstPath = wire.getAttribute("d");
  const other = document.querySelectorAll(".otter-canvas-wire-group")[1].querySelector("path")!;
  const otherPath = other.getAttribute("d");
  const shifted = structuredClone(explicit);
  shifted.nodes[0].outputPorts![0].point.y = 400;
  render(shifted);
  if (!socket.isConnected || socket.getAttribute("cy") === firstY || wire.getAttribute("d") === firstPath ||
      !other.isConnected || other.getAttribute("d") !== otherPath || !wire.classList.contains("otter-canvas-edge-halo--active")) {
    throw Error("Moving one anchor must preserve selection and the unrelated wire");
  }
  await checkPreview(render);
  root.unmount();
  return `PASS ${medians.join(" ")}`;
}

run().then(finish, e => finish(String(e)));
function finish(body: string) { void network("/result", { method: "POST", body }); }
