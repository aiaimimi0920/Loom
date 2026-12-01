// Owns daemon reads and refresh-key derivation for live and frozen Otter canvases.

import { getLoomDaemonJson } from "../loomApi.ts";
import type {
  CanvasWorkflowSummary,
  OtterCanvasRefreshTriggerInput,
  OtterCanvasSnapshot,
  OtterCanvasSourcesResponse,
} from "./types.ts";

interface CanvasWorkflowListResponse {
  workflows?: CanvasWorkflowSummary[];
}

export const DEFAULT_LIVE_CANVAS_TARGET = "device:device-000-local";

export function getOtterCanvasRefreshTrigger(input: OtterCanvasRefreshTriggerInput): string | null {
  if (input.connectionState !== "online") return null;
  return JSON.stringify([input.baseUrl, input.refreshVersion]);
}

export async function readOtterCanvasSnapshot(
  baseUrl: string,
  target?: string,
): Promise<OtterCanvasSnapshot> {
  const trimmed = target?.trim();
  const path =
    trimmed && trimmed !== DEFAULT_LIVE_CANVAS_TARGET
      ? `/v1/hook-bridge/canvas?target=${encodeURIComponent(trimmed)}`
      : "/v1/hook-bridge/canvas";
  return await getLoomDaemonJson<OtterCanvasSnapshot>(baseUrl, path);
}

export async function listOtterCanvasSources(baseUrl: string): Promise<OtterCanvasSourcesResponse> {
  const response = await getLoomDaemonJson<Partial<OtterCanvasSourcesResponse>>(
    baseUrl,
    "/v1/hook-bridge/canvas/sources",
  );
  return {
    devices: Array.isArray(response.devices) ? response.devices : [],
    desktops: Array.isArray(response.desktops) ? response.desktops : [],
  };
}

export async function listCanvasWorkflows(baseUrl: string): Promise<CanvasWorkflowSummary[]> {
  const response = await getLoomDaemonJson<CanvasWorkflowListResponse>(
    baseUrl,
    "/v1/hook-bridge/canvas/workflows",
  );
  return Array.isArray(response.workflows) ? response.workflows : [];
}

export async function readCanvasWorkflowSnapshot(
  baseUrl: string,
  workflowId: string,
): Promise<OtterCanvasSnapshot> {
  return await getLoomDaemonJson<OtterCanvasSnapshot>(
    baseUrl,
    `/v1/hook-bridge/canvas/workflows/${encodeURIComponent(workflowId)}`,
  );
}
