// Compare only the inputs to each drawing layer. Live reads can replace every object
// even when just one preview changed, and revision alone does not identify geometry.
import type { OtterCanvasNode, OtterCanvasSnapshot } from "../../services/otterCanvas/types.ts";
import { sameBox, sameEdges } from "../../services/otterCanvas/overlayInputs.ts";
export { sameHighlight, sameOverlay } from "../../services/otterCanvas/overlayInputs.ts";

export function sameNodeDisplay(a: OtterCanvasNode, b: OtterCanvasNode) {
  return a === b || (sameBox(a, b) && a.kind === b.kind && a.label === b.label && a.status === b.status &&
    a.errorMessage === b.errorMessage && a.opacity === b.opacity && a.previewAvailable === b.previewAvailable &&
    a.previewUrl === b.previewUrl && (a.crop === b.crop || (
      a.crop?.imageWidthRatio === b.crop?.imageWidthRatio && a.crop?.imageHeightRatio === b.crop?.imageHeightRatio &&
      a.crop?.offsetXRatio === b.crop?.offsetXRatio && a.crop?.offsetYRatio === b.crop?.offsetYRatio
    )));
}

export function sameMinimapGraph(a: OtterCanvasSnapshot, b: OtterCanvasSnapshot) {
  return a === b || (a.nodes.length === b.nodes.length && a.nodes.every((node, i) => sameBox(node, b.nodes[i])) &&
    sameEdges(a.edges, b.edges));
}
