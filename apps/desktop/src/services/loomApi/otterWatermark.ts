import type { Watermark } from "../../components/settings/otterWatermarkDraft.ts";
import { randomId } from "../randomId.ts";
import { getJson, postJson } from "./transport.ts";

const protocol = "neuro.otter.watermark.v1";
const identifier = (value: unknown): value is string =>
  typeof value === "string" && /^[a-zA-Z0-9_-]{1,64}$/.test(value);
const revision = (value: unknown): value is string =>
  typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const object = (value: unknown): Record<string, unknown> | undefined =>
  value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
const integer = (value: unknown, min: number, max: number): value is number =>
  typeof value === "number" && Number.isInteger(value) && value >= min && value <= max;

export type WatermarkSnapshot = {
  mark: Watermark;
  revision: string;
  receiverGeneration: string;
};

class WatermarkError extends Error {
  constructor(readonly reason: "offline" | "unsupported" | "unavailable" | "profileUnavailable" | "unconfirmed" | "conflict" | "rejected") {
    super(reason);
  }
}

export function watermarkErrorKey(error: unknown): string | undefined {
  if (error instanceof WatermarkError) return error.reason;
  if (!(error instanceof Error)) return undefined;
  const code = error.message.match(/\bwatermark_[a-z_]+\b/)?.[0];
  if (code === "watermark_receiver_offline") return "offline";
  if (code === "watermark_revision_conflict" || code === "watermark_receiver_changed" ||
      code === "watermark_request_in_flight") return "conflict";
  if (code === "watermark_device_unavailable") return "unpaired";
  if (code === "watermark_profile_unavailable") return "profileUnavailable";
  return undefined;
}

function readMark(value: unknown): Watermark {
  const m = object(value);
  if (!m || typeof m.enabled !== "boolean" || typeof m.pattern !== "string" ||
      m.pattern.length > 256 || !integer(m.position, 0, 5) || !integer(m.angle, -45, 45) ||
      !Array.isArray(m.step) || m.step.length !== 2 || !m.step.every((n) => integer(n, 48, 1000000)) ||
      !integer(m.size, 8, 96) || !integer(m.rgb, 0, 0xffffff) || !integer(m.opacity, 5, 80)) {
    throw new WatermarkError("unavailable");
  }
  return m as Watermark;
}

function target(value: unknown, deviceId: string): Record<string, unknown> {
  const data = object(value);
  if (!data || data.protocol !== protocol || data.deviceId !== deviceId) throw new WatermarkError("unavailable");
  return data;
}

function readSnapshot(view: Record<string, unknown>): WatermarkSnapshot {
  if (view.state === "offline" || view.state === "unsupported") throw new WatermarkError(view.state);
  if (view.state === "unavailable") throw new WatermarkError("profileUnavailable");
  const snapshot = object(view.snapshot);
  if (view.state !== "ready" || !snapshot || !revision(snapshot.revision) || !identifier(view.receiverGeneration)) {
    throw new WatermarkError("unavailable");
  }
  return { mark: readMark(snapshot.mark), revision: snapshot.revision, receiverGeneration: view.receiverGeneration };
}

const pathFor = (id: string) => `/v1/devices/${encodeURIComponent(id)}/watermark`;

export async function readDeviceWatermark(baseUrl: string, id: string): Promise<WatermarkSnapshot> {
  return readSnapshot(target(await getJson(baseUrl, pathFor(id)), id));
}

function waitForReceipt(signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", done);
      resolve();
    };
    const timer = setTimeout(done, 600);
    if (signal.aborted) done();
    else signal.addEventListener("abort", done, { once: true });
  });
}

export async function saveDeviceWatermark(
  baseUrl: string, id: string, mark: Watermark, before: WatermarkSnapshot, signal: AbortSignal,
): Promise<WatermarkSnapshot> {
  const { receiverGeneration, revision: expectedRevision } = before;
  if (!identifier(receiverGeneration) || !revision(expectedRevision)) throw new WatermarkError("unavailable");
  signal.throwIfAborted();
  const requestId = randomId();
  const expires = performance.now() + 17_000;
  const submitted = target(await postJson(baseUrl, `${pathFor(id)}-requests`, {
    requestId, receiverGeneration, expectedRevision, mark,
  }), id);
  if (submitted.receiverGeneration !== receiverGeneration || object(submitted.receipt)?.requestId !== requestId) {
    throw new WatermarkError("unconfirmed");
  }
  while (performance.now() < expires && !signal.aborted) {
    let view;
    try {
      view = target(await getJson(baseUrl, pathFor(id)), id);
    } catch {
      throw new WatermarkError("unconfirmed");
    }
    signal.throwIfAborted();
    if (view.receiverGeneration !== receiverGeneration || !Array.isArray(view.receipts)) break;
    const receipt = view.receipts.map(object).find((r) => r?.requestId === requestId);
    if (!receipt || receipt.status === "unknown") break;
    if (receipt.status === "conflict" || receipt.status === "rejected") throw new WatermarkError(receipt.status);
    if (receipt.status === "applied" && revision(receipt.appliedRevision) && receipt.appliedRevision !== expectedRevision) {
      return readSnapshot(view);
    }
    await waitForReceipt(signal);
  }
  throw new WatermarkError("unconfirmed");
}
