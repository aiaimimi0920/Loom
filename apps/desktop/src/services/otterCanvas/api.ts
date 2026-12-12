// Owns daemon reads and refresh-key derivation for live and frozen Otter canvases.

import { uiText } from "../../i18n/index.ts";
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

function canvasPath(target?: string): string {
  const trimmed = target?.trim();
  return trimmed && trimmed !== DEFAULT_LIVE_CANVAS_TARGET
    ? `/v1/hook-bridge/canvas?target=${encodeURIComponent(trimmed)}`
    : "/v1/hook-bridge/canvas";
}

export async function readOtterCanvasSnapshot(
  baseUrl: string,
  target?: string,
): Promise<OtterCanvasSnapshot> {
  return await getLoomDaemonJson<OtterCanvasSnapshot>(baseUrl, canvasPath(target));
}

function isCanvasSnapshot(value: unknown): value is OtterCanvasSnapshot {
  if (typeof value !== "object" || !value) return false;
  const snapshot = value as Partial<OtterCanvasSnapshot>;
  return typeof snapshot.available === "boolean" && typeof snapshot.revision === "string" &&
    !!snapshot.bounds && Array.isArray(snapshot.nodes) && Array.isArray(snapshot.edges) &&
    Array.isArray(snapshot.warnings);
}

// Each single-flight owner creates its own reader. An old request can update
// only its abandoned cursor, never the active daemon/target's next query.
export function createOtterCanvasReader(baseUrl: string, target?: string) {
  const path = canvasPath(target);
  const prefix = `${path}${path.includes("?") ? "&" : "?"}ifCanvasToken=`;
  let token = "initial";
  return {
    baseUrl,
    async read(): Promise<OtterCanvasSnapshot | null> {
      const reply = await getLoomDaemonJson<unknown>(baseUrl, prefix + token);
      if (reply && typeof reply === "object") {
        if ("unchanged" in reply && reply.unchanged === true && token !== "initial") return null;
        if ("canvasToken" in reply && typeof reply.canvasToken === "string" &&
            /^[0-9a-f]{64}$/.test(reply.canvasToken) && "snapshot" in reply && isCanvasSnapshot(reply.snapshot)) {
          token = reply.canvasToken;
          return { ...reply.snapshot, canvasToken: token };
        }
        // Earlier daemons ignore unknown query fields and send the plain snapshot.
        if (isCanvasSnapshot(reply)) {
          token = "initial";
          return reply;
        }
      }
      throw new Error(uiText("otter.canvas.readFailed"));
    },
  };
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
