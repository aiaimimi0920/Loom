import { useState } from "react";
import { createRoot } from "react-dom/client";
import { LoomUiProvider } from "../src/components/LoomUiProvider";
import { VirtualScreenCanvas } from "../src/components/devices/VirtualScreenCanvas";
import { WallImageImport } from "../src/components/devices/WallImageImport";
import { setLanguage } from "../src/i18n/index";
import { WALL_PROTOCOL_VERSION, type WallEndpoint, type WallLayout } from "../src/services/loomApi/wallTypes";
import { tilePixelCrop } from "../src/services/virtualScreenGeometry";

setLanguage("en");
const endpoint: WallEndpoint = {
  protocolVersion: WALL_PROTOCOL_VERSION, endpointId: "physical", deviceId: "device", outputId: "out",
  pixelSize: { width: 1920, height: 1080 }, renderModes: ["image"], inputCapabilities: [],
};
const initial: WallLayout = {
  protocolVersion: WALL_PROTOCOL_VERSION, wallId: "wall", revision: 1,
  bounds: { x: 0, y: 0, width: 1920, height: 1080 }, placements: [],
  tiles: [{
    tileId: "slice", endpointId: endpoint.endpointId, rotation: "deg0",
    rect: { x: 0, y: 0, width: 960, height: 540 },
    crop: { x: 0.25, y: 0.25, width: 0.5, height: 0.5 },
  }],
};
const endpoints = new Map([[endpoint.endpointId, endpoint]]);
const noop = () => {};
const imported: string[] = [];
let current = initial;
function Fixture() {
  const [baseUrl, setBaseUrl] = useState("/first");
  const [layout, setLayout] = useState(initial);
  const [selected, setSelected] = useState<string | null>("slice");
  return <>
    <button id="switch" onClick={() => setBaseUrl("/second")}>Switch daemon</button>
    <WallImageImport baseUrl={baseUrl} onImported={value => imported.push(value.source.id)} />
    <VirtualScreenCanvas layout={layout} allLayouts={[layout]} colorIndex={0} endpointsById={endpoints}
      deviceNamesByEndpoint={new Map()} selectedTileId={selected} onSelectTile={setSelected} croppingTileId={null}
      onCroppingTileChange={noop} drawingFrame={false} onDrawingFrameChange={noop} partitionSnap={false}
      fitTrigger={0} onOpenDrawer={noop} onChangeLayout={next => { current = next; setLayout(next); }}
      onDropEndpoint={noop} onZoomPercentChange={noop} />
  </>;
}

const realFetch = window.fetch.bind(window);
const requests = new Map<string, () => void>();
const resourceId = (url: string) => `sha256:${(url.startsWith("/first/") ? "a" : "b").repeat(64)}`;
window.fetch = async (input, init) => {
  const url = String(input);
  if (!url.endsWith("/v1/surfaces/resources")) return realFetch(input, init);
  const body = JSON.parse(String(init?.body));
  await new Promise<void>(resolve => requests.set(url, resolve));
  return Response.json({ resource: {
    resourceId: resourceId(url), kind: body.kind, mime: body.mime, size: atob(body.dataBase64).length,
  } });
};

const picker = () => document.querySelector<HTMLInputElement>('input[type="file"]')!;
const tick = () => new Promise(resolve => setTimeout(resolve, 0));
function check(value: unknown, message: string) { if (!value) throw Error(message); }
async function until(value: () => unknown, message: string) {
  const end = performance.now() + 3000;
  while (!value()) { check(performance.now() < end, message); await tick(); }
}
function chooseImage() {
  const file = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], "fixture.png", { type: "image/png" });
  const files = new DataTransfer();
  files.items.add(file);
  const input = picker();
  check(!input.disabled, "wall image picker remained disabled after switching daemon");
  input.files = files.files;
  input.dispatchEvent(new Event("change", { bubbles: true }));
}

async function run() {
  createRoot(document.getElementById("root")!).render(<LoomUiProvider><Fixture /></LoomUiProvider>);
  const split = () => [...document.querySelectorAll("button")].find(button => button.textContent?.trim() === "Split V");
  await until(split, "virtual screen split control missing");
  split()!.click();
  await until(() => current.tiles.length === 2, "vertical split did not apply");
  const [first, second] = current.tiles.map(tile => tilePixelCrop(tile, endpoint));
  check(first.y === 270 && first.height === 270 && second.y === 540 && second.height === 270,
    `vertical split did not partition the original cropped screen: ${JSON.stringify([first, second])}`);

  const old = "/first/v1/surfaces/resources", next = "/second/v1/surfaces/resources";
  chooseImage();
  await until(() => requests.has(old) && picker().disabled, "first upload did not begin");
  document.getElementById("switch")!.click();
  await tick();
  chooseImage();
  await until(() => requests.has(next) && picker().disabled, "second daemon upload did not begin");
  requests.get(old)!();
  await tick(); await tick();
  check(picker().disabled && imported.length === 0, "old upload modified the active picker or wall source");
  requests.get(next)!();
  await until(() => !picker().disabled && imported.length === 1, "active upload did not finish");
  check(imported[0] === resourceId(next), "wall selected an image from the previous daemon");
}

void run().then(
  () => realFetch("/result", { method: "POST", body: "PASS" }),
  error => realFetch("/result", { method: "POST", body: String(error) }),
);
