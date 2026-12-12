// Admin-only image settings. No API credentials, image bytes, or task submissions cross this API.
import { normalizeGatewayOriginInput, type RouteTarget } from "./aiModels.ts";
import { getJson, postJson, putJson } from "./transport.ts";

export type ImageChannel = Exclude<RouteTarget, "local_gguf">;
export const imageOperations = ["edit", "mask", "reference", "extract", "extractAndFill", "layers"] as const;
export type ImageOperation = (typeof imageOperations)[number];

export interface ImageAccess {
  channel: ImageChannel;
  model: string;
  timeoutSeconds: number;
  allowLocalAdmin: boolean;
  allowedDeviceIds: string[];
  operations: ImageOperation[];
}

export interface ImageConfig extends ImageAccess {
  version: 1;
  configId: string;
  enabled: boolean;
  granted: boolean;
  configured: boolean;
  hasToken: boolean;
  baseUrl: string | null;
  origins: Record<ImageChannel, string | null>;
  reason: "gateway_changed" | "gateway_unconfigured" | "local_only" | null;
  verification: "unverified";
  devices: { deviceId: string; name: string }[];
  limits: {
    maxReferences: number;
    maxSide: number;
    maxImageBytes: number;
    maxInputBytes: number;
    maxOutputBytes: number;
    maxPromptBytes: number;
    maxDecodedBytes: number;
    maxLayers: number;
    formats: string[];
  };
}

const configPath = "/v1/ai/images/config";
const record = (v: unknown): v is Record<string, unknown> =>
  v !== null && typeof v === "object" && !Array.isArray(v);
const identifier = (v: unknown): v is string =>
  typeof v === "string" && v.length > 0 && v.length <= 256 && v === v.trim() && !/\p{Cc}/u.test(v);
const boundedList = (v: unknown): v is unknown[] => Array.isArray(v) && v.length <= 1024;
const origin = (v: unknown) =>
  v === null || (typeof v === "string" && /^https?:\/\//i.test(v) && !!normalizeGatewayOriginInput(v));
const validLimit = (v: unknown) => typeof v === "number" && Number.isSafeInteger(v) && v > 0;
const operation = (v: unknown): v is ImageOperation => imageOperations.some((op) => op === v);

function parseConfig(v: unknown): ImageConfig {
  if (!record(v) || v.version !== 1 || !identifier(v.configId) ||
      (v.channel !== "gateway1" && v.channel !== "gateway2") ||
      (v.model !== "" && !identifier(v.model)) ||
      typeof v.timeoutSeconds !== "number" || !validLimit(v.timeoutSeconds) || v.timeoutSeconds > 300 ||
      typeof v.enabled !== "boolean" || typeof v.granted !== "boolean" ||
      (v.enabled && (!v.granted || v.reason !== null || !v.model)) || typeof v.allowLocalAdmin !== "boolean" ||
      typeof v.configured !== "boolean" || typeof v.hasToken !== "boolean" ||
      !origin(v.baseUrl) || !record(v.origins) || !origin(v.origins.gateway1) || !origin(v.origins.gateway2) ||
      ![null, "gateway_changed", "gateway_unconfigured", "local_only"].some((reason) => v.reason === reason) ||
      v.verification !== "unverified" ||
      !boundedList(v.allowedDeviceIds) || !v.allowedDeviceIds.every(identifier) ||
      !boundedList(v.operations) || !v.operations.every(operation) ||
      !boundedList(v.devices) || !v.devices.every((device) =>
        record(device) && identifier(device.deviceId) && typeof device.name === "string" && device.name.length <= 512) ||
      new Set(v.devices.map((device) => (device as { deviceId: string }).deviceId)).size !== v.devices.length) {
    throw new Error("Invalid image configuration");
  }
  const limits = v.limits;
  if (!record(limits) || !boundedList(limits.formats) || !limits.formats.length ||
      !limits.formats.every(identifier) || !Number.isSafeInteger(limits.maxReferences) ||
      Number(limits.maxReferences) < 0 ||
      ![limits.maxSide, limits.maxImageBytes, limits.maxInputBytes, limits.maxOutputBytes,
        limits.maxPromptBytes, limits.maxDecodedBytes, limits.maxLayers].every(validLimit)) {
    throw new Error("Invalid image limits");
  }
  return v as unknown as ImageConfig;
}

export const getImageConfig = async (baseUrl: string, signal: AbortSignal) =>
  parseConfig(await getJson(baseUrl, configPath, signal));

export async function discoverImageModels(baseUrl: string, channel: ImageChannel, signal: AbortSignal) {
  const result = await postJson<unknown>(baseUrl, "/v1/ai/images/models", { channel }, signal);
  if (!record(result) || !boundedList(result.data)) throw new Error("Invalid model directory");
  const ids = result.data.map((item) => {
    if (!record(item) || !identifier(item.id)) throw new Error("Invalid model ID");
    return item.id;
  });
  return [...new Set(ids)];
}

// Changing the destination or losing a grant requires consent again. Never carry over hidden IDs.
export function imageAccess(config: ImageConfig, channel = config.channel, model = config.model): ImageAccess {
  const keep = config.enabled && channel === config.channel && model === config.model;
  const currentDevices = new Set(config.devices.map((device) => device.deviceId));
  return {
    channel,
    model,
    timeoutSeconds: config.timeoutSeconds,
    allowLocalAdmin: keep && config.allowLocalAdmin,
    allowedDeviceIds: keep ? config.allowedDeviceIds.filter((id) => currentDevices.has(id)) : [],
    operations: keep ? config.operations : [],
  };
}

export async function saveImageAccess(baseUrl: string, config: ImageConfig, access: ImageAccess | null) {
  const route = access ?? config;
  const update = {
    expectedConfigId: config.configId,
    enabled: access !== null,
    channel: route.channel,
    model: route.model,
    timeoutSeconds: route.timeoutSeconds,
    allowLocalAdmin: access?.allowLocalAdmin ?? false,
    allowedDeviceIds: access?.allowedDeviceIds ?? [],
    operations: access?.operations ?? [],
  };
  const saved = parseConfig(await putJson(baseUrl, configPath, update));
  // Device order comes from the registry; verify scope, not order or just the HTTP status.
  const sameMembers = (actual: string[], expected: string[]) => {
    const members = new Set(actual);
    return members.size === actual.length && members.size === expected.length && expected.every((id) => members.has(id));
  };
  if (saved.configId === config.configId || saved.enabled !== update.enabled || saved.granted !== update.enabled ||
      saved.channel !== route.channel || saved.model !== route.model || saved.timeoutSeconds !== route.timeoutSeconds ||
      saved.allowLocalAdmin !== update.allowLocalAdmin || !sameMembers(saved.operations, update.operations) ||
      !sameMembers(saved.allowedDeviceIds, update.allowedDeviceIds)) {
    throw new Error("Image configuration changed");
  }
  return saved;
}
