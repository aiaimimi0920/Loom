import { ioSnapshot } from "../src/services/otterCanvas.test-fixtures.ts";

// One component per row, with a long wire crossing the viewport in the middle row.
export function canvasGrid() {
  const ids = Array.from({ length: 1024 }, (_, i) => `pin-${i}`);
  const links: [string, string][] = [];
  ids.forEach((id, i) => { if (i % 32) links.push([ids[i - 1], id]); });
  links.push([ids[512], ids[543]]);
  const scene = ioSnapshot(ids, links);
  scene.bounds = { x: -2400, y: -1600, width: 4800, height: 3200 };
  scene.nodes.forEach((node, i) => {
    node.x = (i % 32) * 150 - 2400;
    node.y = Math.floor(i / 32) * 100 - 1600;
    node.kind = "art";
  });
  return { scene, ids, links };
}
