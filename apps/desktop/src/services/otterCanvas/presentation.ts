// Resolves preview addresses and derives stable UI presentation from snapshot/runtime state.

import { uiText } from "../../i18n/index.ts";
import type {
  OtterCanvasNode,
  OtterCanvasNodePresentation,
  OtterCanvasNodePreviewRuntimeState,
  OtterCanvasSnapshot,
} from "./types.ts";

export function keepNewestOtterCanvasSnapshot(
  previous: OtterCanvasSnapshot | null,
  next: OtterCanvasSnapshot,
): OtterCanvasSnapshot {
  if (previous?.available && !next.available) return previous;
  return previous?.revision === next.revision && previous.available === next.available &&
    previous.canvasToken === next.canvasToken ? previous : next;
}

export interface OwnedCanvasSnapshot {
  owner: string;
  snapshot: OtterCanvasSnapshot;
}

// Revisions and the last available canvas are meaningful only within one daemon/target.
export function updateOwnedCanvasSnapshot(
  previous: OwnedCanvasSnapshot | null,
  owner: string,
  next: OtterCanvasSnapshot,
): OwnedCanvasSnapshot {
  if (!previous || previous.owner !== owner) return { owner, snapshot: next };
  const snapshot = keepNewestOtterCanvasSnapshot(previous.snapshot, next);
  return snapshot === previous.snapshot ? previous : { owner, snapshot };
}

export function resolveOtterCanvasPreviewUrl(baseUrl: string, node: OtterCanvasNode): string | null {
  if (!node.previewAvailable || !node.previewUrl) return null;
  const normalizedBaseUrl = baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`;
  return new URL(node.previewUrl, normalizedBaseUrl).toString();
}

const displaysExecutionFailure = (node: OtterCanvasNode) => node.kind === "art" && node.status === "error";

// An execution failure always displays its error, never its previous image.
// Other nodes keep the daemon-relative path including its revision cache token.
export function otterCanvasPreviewPath(node: OtterCanvasNode): string | null {
  if (displaysExecutionFailure(node) || !node.previewAvailable || !node.previewUrl) return null;
  return node.previewUrl;
}

export function getOtterCanvasNodePresentation(
  node: OtterCanvasNode,
  runtime: OtterCanvasNodePreviewRuntimeState,
): OtterCanvasNodePresentation {
  if (displaysExecutionFailure(node)) {
    return {
      showPreviewImage: false,
      placeholderText: uiText("otter.node.executionFailed"),
      detailText: node.errorMessage?.trim() || null,
      placeholderTone: "error",
    };
  }
  if (!runtime.hasResolvedPreview || runtime.previewFailed) {
    return {
      showPreviewImage: false,
      placeholderText: uiText("otter.node.previewUnavailable"),
      detailText: null,
      placeholderTone: "neutral",
    };
  }
  return {
    showPreviewImage: true,
    placeholderText: null,
    detailText: null,
    placeholderTone: "neutral",
  };
}
