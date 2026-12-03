import { getJson, postJson, putJson } from "./transport.ts";

export type OtterApprovalPolicy = "manual" | "lan" | "authenticated";
export interface LoomConnectionIdentity {
  protocolVersion: "loom.connection.v1";
  loomId: string;
  name: string;
  discoverable: boolean;
  endpoint: string | null;
  approval: OtterApprovalPolicy;
  passwordRequired: boolean;
}
export interface OtterConnectionRequest {
  id: string;
  deviceId: string;
  name: string;
  phase: "pending" | "approved" | "rejected" | "cancelled";
  expiresAtMs: number;
}
export interface OtterConnectionsView {
  loom: LoomConnectionIdentity;
  requests: OtterConnectionRequest[];
}
export interface OtterConnectionPolicyDraft {
  name: string;
  discoverable: boolean;
  endpoint: string | null;
  approval: OtterApprovalPolicy;
  password?: string;
}
export interface LoomLanView {
  enabled: boolean;
  listening: boolean;
  host: string;
  port: number;
  endpoint: string | null;
  error: string | null;
}
export interface LoomLanDraft {
  enabled: boolean;
  host: string;
  port: string;
}
export interface LoomLanUpdatePayload {
  enabled: boolean;
  host: string;
  port: number;
}
export type LoomLanValidationResult =
  | { ok: true; value: LoomLanUpdatePayload }
  | { ok: false; error: "portRange" | "privateIpv4Required" };

export const loadOtterConnections = (baseUrl: string) => getJson<OtterConnectionsView>(baseUrl, "/v1/otter/connections");
export const saveOtterConnectionPolicy = (baseUrl: string, draft: OtterConnectionPolicyDraft) =>
  putJson<LoomConnectionIdentity>(baseUrl, "/v1/otter/connections/policy", draft);
export const decideOtterConnection = (baseUrl: string, requestId: string, approve: boolean) =>
  postJson<OtterConnectionRequest>(baseUrl, "/v1/otter/connections/decision", { requestId, approve });
export const loadLoomLanSettings = (baseUrl: string) => getJson<LoomLanView>(baseUrl, "/v1/otter/connections/lan");
export const saveLoomLanSettings = (baseUrl: string, payload: LoomLanUpdatePayload) =>
  putJson<LoomLanView>(baseUrl, "/v1/otter/connections/lan", payload);

/** Do not offer loopback or TUN benchmarking addresses as a usable LAN endpoint. */
export function isPrivateIpv4(host: string): boolean {
  const parts = host.split(".");
  if (parts.length !== 4 || parts.some((part) => !/^\d{1,3}$/.test(part) || Number(part) > 255)) return false;
  const [a, b] = parts.map(Number);
  return (
    a === 10 ||
    (a === 172 && b >= 16 && b <= 31) ||
    (a === 192 && b === 168) ||
    (a === 100 && b >= 64 && b <= 127)
  );
}

export function formatLanEndpointLabel(endpoint: string | null): string {
  return (endpoint ?? "").replace(/^https?:\/\//, "");
}

export function isLoomLanDirty(view: LoomLanView | null, draft: LoomLanDraft): boolean {
  if (!view) return false;
  const currentHost = view.host === "127.0.0.1" ? "" : view.host;
  return draft.enabled !== view.enabled || draft.host.trim() !== currentHost || draft.port !== String(view.port);
}

export function resolveLoomLanPayload(draft: LoomLanDraft, fallbackHost = "127.0.0.1"): LoomLanValidationResult {
  if (!/^\d{4,5}$/.test(draft.port) || Number(draft.port) < 1024 || Number(draft.port) > 65535) {
    return { ok: false, error: "portRange" };
  }
  const trimmedHost = draft.host.trim();
  if (draft.enabled) {
    if (!isPrivateIpv4(trimmedHost)) return { ok: false, error: "privateIpv4Required" };
    return { ok: true, value: { enabled: true, host: trimmedHost, port: Number(draft.port) } };
  }
  if (trimmedHost && trimmedHost !== "127.0.0.1" && !isPrivateIpv4(trimmedHost)) {
    return { ok: false, error: "privateIpv4Required" };
  }
  const host = isPrivateIpv4(trimmedHost)
    ? trimmedHost
    : isPrivateIpv4(fallbackHost)
      ? fallbackHost
      : "127.0.0.1";
  return { ok: true, value: { enabled: false, host, port: Number(draft.port) } };
}
