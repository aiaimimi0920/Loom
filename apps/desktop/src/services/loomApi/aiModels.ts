import { getJson, postJson, putJson } from "./transport.ts";

export type AiMode = "local" | "gateway" | "auto";
export type RouteTarget = "local_gguf" | "gateway1" | "gateway2";
export type AiLocal =
  | { source: "managed"; model: string | null }
  | { source: "external"; origin: string; model: string };

export type CapabilityModelBinding =
  | { kind: "managed"; model: string }
  | { kind: "external"; origin?: string; model: string }
  | { kind: "gateway"; model?: string }
  | { kind: "gateway2"; model?: string };

export interface AiSettings {
  mode: AiMode;
  local: AiLocal;
  idleSeconds: number;
  primaryRoute?: RouteTarget | null;
  fallbackRoute?: RouteTarget | null;
  gatewayModels?: string[];
  secondaryGatewayModels?: string[];
  externalModels?: string[];
  capabilityModels?: Record<string, CapabilityModelBinding>;
}

export interface AiStatus {
  configured: boolean;
  origin_kind?: string;
  base_url?: string;
  model?: string;
  has_token: boolean;
  timeout_seconds?: number;
  routing?: {
    mode: AiMode;
    localReady: boolean;
    runtime?: { state: string; activeModel?: string; idleRemainingSeconds: number | null };
  };
}

export interface ModelDownload {
  id: string;
  file: string;
  runtime?: boolean;
  downloadEngine?: string;
  receivedBytes: number;
  totalBytes: number | null;
  speedBytesPerSec?: number;
  state:
    | "downloading"
    | "paused"
    | "verifying"
    | "installing"
    | "cancelling"
    | "cancelled"
    | "completed"
    | "failed";
  message: string | null;
}

export type ModelCategory = "lightweight" | "translation" | "general" | "reasoning" | "coding" | string;

export interface RecommendedModel {
  id: string;
  name: string;
  family?: string;
  params?: string;
  quant?: string;
  category?: ModelCategory;
  file: string;
  bytes: number;
  sha256: string;
}

export interface AiModelInventory {
  settings: AiSettings;
  persisted?: boolean;
  localReady: boolean;
  secondaryGateway?: AiStatus;
  runtimeAvailable: boolean;
  nativeDownloadEngine?: boolean;
  runtimeDownloadAvailable: boolean;
  runtime: {
    state: "stopped" | "starting" | "running";
    activeModel?: string;
    idleRemainingSeconds: number | null;
  };
  models: Array<{ name: string; bytes: number }>;
  recommendations: RecommendedModel[];
  download: ModelDownload | null;
}

export type ModelDownloadRequest =
  | { kind: "recommended"; id: string }
  | { kind: "custom"; url: string; sha256?: string }
  | { kind: "runtime" };

export interface GatewayUpdate {
  enabled: boolean;
  baseUrl: string;
  defaultModel?: string;
  authToken?: string;
  clearAuthToken?: boolean;
  timeoutSeconds?: number;
}

export interface SelectableModelOption {
  value: string;
  label: string;
}

export interface ModelPackageGroups {
  defaultModelLabel: string | null;
  hasAnyModel: boolean;
  managed: SelectableModelOption[];
  gateway1: SelectableModelOption[];
  gateway2: SelectableModelOption[];
}

export const getAiStatus = (baseUrl: string) => getJson<AiStatus>(baseUrl, "/v1/ai/status");
export const getAiModels = (baseUrl: string) => getJson<AiModelInventory>(baseUrl, "/v1/ai/routing");
export const saveAiSettings = (baseUrl: string, value: AiSettings) =>
  putJson<AiModelInventory>(baseUrl, "/v1/ai/routing", value);
export const saveCapabilityModelBinding = (
  baseUrl: string,
  qualifiedId: string,
  binding: CapabilityModelBinding | null,
) =>
  putJson<AiModelInventory>(baseUrl, "/v1/ai/capability-model", { qualifiedId, binding });
export const saveAiGateway = (baseUrl: string, value: GatewayUpdate) =>
  putJson<AiStatus>(baseUrl, "/v1/ai/config", value);
export const saveSecondaryGateway = (baseUrl: string, value: GatewayUpdate) =>
  putJson<AiModelInventory>(baseUrl, "/v1/ai/secondary-config", value);

export const fetchGatewayRemoteModels = async (
  baseUrl: string,
  probe?: { gatewayOrigin?: string; authToken?: string },
): Promise<string[]> => {
  const res = probe?.gatewayOrigin
    ? await postJson<{ data?: Array<{ id?: string }>; models?: Array<{ id?: string; name?: string }> }>(
        baseUrl,
        "/v1/ai/gateway-models",
        {
          baseUrl: probe.gatewayOrigin,
          ...(probe.authToken ? { authToken: probe.authToken } : {}),
        },
      )
    : await getJson<{ data?: Array<{ id?: string }>; models?: Array<{ id?: string; name?: string }> }>(
        baseUrl,
        "/v1/ai/gateway-models",
      );
  const items = res.data ?? res.models ?? [];
  return items
    .map((entry) => {
      const id =
        typeof entry.id === "string"
          ? entry.id
          : "name" in entry && typeof entry.name === "string"
            ? entry.name
            : "";
      return id.trim();
    })
    .filter(Boolean);
};

export const syncSecondaryGatewayModels = (
  baseUrl: string,
  value: { baseUrl?: string; authToken?: string },
) =>
  postJson<{ models: string[]; inventory: AiModelInventory }>(
    baseUrl,
    "/v1/ai/secondary-models",
    value,
  );

export const startAiDownload = (baseUrl: string, value: ModelDownloadRequest) =>
  postJson<ModelDownload>(baseUrl, "/v1/ai/local-models/download", value);
export const pauseAiDownload = (baseUrl: string, id: string, paused: boolean) =>
  postJson<ModelDownload>(baseUrl, "/v1/ai/local-models/pause", { id, paused });
export const cancelAiDownload = (baseUrl: string, id: string, discard: boolean) =>
  postJson<ModelDownload>(baseUrl, "/v1/ai/local-models/cancel", { id, discard });
export const deleteAiModel = (baseUrl: string, name: string) =>
  postJson<AiModelInventory>(baseUrl, "/v1/ai/local-models/delete", { name });
export const stopAiRuntime = (baseUrl: string) => postJson(baseUrl, "/v1/ai/runtime/stop", {});
export const testAiChannel = (
  baseUrl: string,
  channel: RouteTarget,
  model?: string,
) =>
  postJson<{ ok: boolean; model: string; source: string }>(baseUrl, "/v1/ai/test", {
    channel,
    mode: channel === "local_gguf" ? "local" : "gateway",
    ...(model ? { model } : {}),
  });

/** Normalizes shorthand local/LAN/HTTPS gateway inputs, accepting optional `/v1` suffix and clean reverse-proxy subpaths. */
export function normalizeGatewayOriginInput(raw: string): string | null {
  const text = raw.trim();
  if (!text || text.length > 512 || /[\s\\@#?\0-\x1f\x7f]/.test(text)) return null;
  const barePort = text.startsWith(":") ? text.slice(1) : text;
  if (/^\d+$/.test(barePort)) {
    const port = Number(barePort);
    return port >= 1 && port <= 65535 ? `http://127.0.0.1:${port}` : null;
  }
  let candidate = text;
  if (!candidate.includes("://")) {
    if (/^localhost(?::\d+)?(?:\/.*)?$/i.test(candidate)) {
      candidate = `http://127.0.0.1${candidate.slice("localhost".length)}`;
    } else if (
      /^(?:127\.|10\.|192\.168\.|172\.(?:1[6-9]|2\d|3[01])\.|\[(?:fd|fc|::1\b))/i.test(candidate)
    ) {
      candidate = `http://${candidate}`;
    } else {
      candidate = `https://${candidate}`;
    }
  } else if (/^https?:\/\/localhost(?::\d+)?(?:\/.*)?$/i.test(candidate)) {
    candidate = candidate.replace(/^(https?:\/\/)localhost/i, "$1127.0.0.1");
  }
  const schemeSep = candidate.indexOf("://");
  if (schemeSep <= 0) return null;
  const afterScheme = candidate.slice(schemeSep + 3);
  if (!afterScheme) return null;
  const slashIdx = afterScheme.indexOf("/");
  if (slashIdx >= 0) {
    const trimmedTail = afterScheme.slice(slashIdx + 1).replace(/\/$/, "");
    if (
      afterScheme.slice(slashIdx).startsWith("//") ||
      (trimmedTail.length > 0 &&
        trimmedTail.split("/").some((seg) => !seg || seg === "." || seg === ".."))
    ) {
      return null;
    }
  }
  try {
    const url = new URL(candidate);
    if (
      (url.protocol !== "http:" && url.protocol !== "https:") ||
      url.username ||
      url.password ||
      url.search ||
      url.hash ||
      /%2[ef]|%5c/i.test(url.pathname)
    ) {
      return null;
    }
    if (url.protocol === "http:") {
      const host = url.hostname;
      const localOrLan =
        /^127(?:\.\d{1,3}){3}$/.test(host) ||
        /^10(?:\.\d{1,3}){3}$/.test(host) ||
        /^192\.168(?:\.\d{1,3}){2}$/.test(host) ||
        /^172\.(?:1[6-9]|2\d|3[01])(?:\.\d{1,3}){2}$/.test(host) ||
        host === "[::1]" ||
        /^\[f[cd][0-9a-f:]*\]$/i.test(host);
      if (!localOrLan) return null;
    }
    const segs = url.pathname.replace(/\/$/, "").split("/").filter(Boolean);
    if (segs.length > 0 && segs[segs.length - 1] === "v1") {
      segs.pop();
    }
    const prefix = segs.length > 0 ? `/${segs.join("/")}` : "";
    return `${url.protocol}//${url.host}${prefix}`;
  } catch {
    return null;
  }
}

export function validGatewayOrigin(value: string): boolean {
  return normalizeGatewayOriginInput(value) !== null;
}

export function resolveDualRoutes(
  inventory: AiModelInventory,
  gateway1: AiStatus,
): { primary: RouteTarget; fallback: RouteTarget | null } {
  const { settings } = inventory;
  if (settings.primaryRoute) {
    const fallback =
      settings.fallbackRoute && settings.fallbackRoute !== settings.primaryRoute
        ? settings.fallbackRoute
        : null;
    return { primary: settings.primaryRoute, fallback };
  }
  if (settings.mode === "local") {
    return { primary: "local_gguf", fallback: null };
  }
  if (settings.mode === "auto") {
    if (inventory.localReady && settings.local.source === "managed") {
      return {
        primary: "local_gguf",
        fallback: gateway1.configured ? "gateway1" : null,
      };
    }
    return {
      primary: "gateway1",
      fallback: inventory.secondaryGateway?.configured ? "gateway2" : null,
    };
  }
  return {
    primary: "gateway1",
    fallback: inventory.secondaryGateway?.configured ? "gateway2" : null,
  };
}

export function modeFromDualRoutes(
  primary: RouteTarget,
  fallback: RouteTarget | null,
): AiMode {
  if (primary === "local_gguf" && !fallback) return "local";
  if (primary === "local_gguf" || fallback === "local_gguf") return "auto";
  return "gateway";
}

export function encodeCapabilityBinding(binding?: CapabilityModelBinding | null): string {
  if (!binding) return "default";
  if (binding.kind === "managed") return `managed:${binding.model}`;
  if (binding.kind === "gateway2") return `gateway2:${binding.model ?? ""}`;
  if (binding.kind === "external") return `external:${JSON.stringify([binding.model, binding.origin ?? null])}`;
  return `gateway:${binding.model ?? ""}`;
}

export function decodeCapabilityBinding(encoded: string): CapabilityModelBinding | null {
  if (!encoded || encoded === "default") return null;
  const colon = encoded.indexOf(":");
  if (colon <= 0) return null;
  const kind = encoded.slice(0, colon);
  const target = encoded.slice(colon + 1);
  if (kind === "managed" && target) return { kind: "managed", model: target };
  if (kind === "external") {
    try {
      const parts: unknown = JSON.parse(target);
      if (Array.isArray(parts) && parts.length === 2 && typeof parts[0] === "string" && parts[0]) {
        const [model, origin] = parts;
        if (typeof origin === "string") return { kind: "external", model, origin };
        if (origin === null) return { kind: "external", model };
      }
    } catch {
      return null;
    }
  }
  if (kind === "gateway2") return target ? { kind: "gateway2", model: target } : { kind: "gateway2" };
  if (kind === "gateway") return target ? { kind: "gateway", model: target } : { kind: "gateway" };
  return null;
}

export function displayModelName(file: string, recommendations: RecommendedModel[] = []): string {
  const matched = recommendations.find((rec) => rec.file.toLowerCase() === file.toLowerCase());
  if (matched) return matched.name;
  return file.replace(/\.gguf$/i, "");
}

export function shortGatewayHost(url?: string): string {
  if (!url) return "";
  try {
    const parsed = new URL(url);
    const suffix = parsed.pathname === "/" ? "" : parsed.pathname.replace(/\/$/, "");
    return `${parsed.host}${suffix}`;
  } catch {
    return url;
  }
}

export function buildModelPackageGroups(
  inventory: AiModelInventory | null,
  gateway1: AiStatus | null,
): ModelPackageGroups {
  const recs = inventory?.recommendations ?? [];
  const managed = (inventory?.models ?? []).map((item) => ({
    value: `managed:${item.name}`,
    label: displayModelName(item.name, recs),
  }));

  const gw1Set = new Set<string>();
  if (gateway1?.configured && gateway1.model) gw1Set.add(gateway1.model);
  for (const name of inventory?.settings.gatewayModels ?? []) {
    if (name.trim()) gw1Set.add(name.trim());
  }
  const gw1Options = [...gw1Set].map((name) => ({
    value: `gateway:${name}`,
    label: name,
  }));

  const secondary = inventory?.secondaryGateway;
  const gw2Set = new Set<string>();
  if (secondary?.configured && secondary.model) gw2Set.add(secondary.model);
  for (const name of inventory?.settings.secondaryGatewayModels ?? []) {
    if (name.trim()) gw2Set.add(name.trim());
  }
  const gw2Options = [...gw2Set].map((name) => ({
    value: `gateway2:${name}`,
    label: name,
  }));

  let defaultModelLabel: string | null = null;
  if (inventory && gateway1) {
    const { primary, fallback } = resolveDualRoutes(inventory, gateway1);
    const labelFor = (step: RouteTarget): string | null => {
      if (step === "local_gguf") {
        return inventory.settings.local.source === "managed" && inventory.settings.local.model
          ? displayModelName(inventory.settings.local.model, recs)
          : null;
      }
      if (step === "gateway1") return gateway1.configured ? (gateway1.model ?? shortGatewayHost(gateway1.base_url)) : null;
      return secondary?.configured ? (secondary.model ?? shortGatewayHost(secondary.base_url)) : null;
    };
    const pLabel = labelFor(primary);
    const fLabel = fallback ? labelFor(fallback) : null;
    defaultModelLabel = pLabel && fLabel ? `${pLabel} → ${fLabel}` : pLabel || fLabel;
  }

  return {
    defaultModelLabel,
    hasAnyModel: managed.length > 0 || gw1Options.length > 0 || gw2Options.length > 0,
    managed,
    gateway1: gw1Options,
    gateway2: gw2Options,
  };
}
