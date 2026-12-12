// Shared Tauri/HTTP transport selection, response normalization, and daemon preview access.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { uiFormat, uiText } from "../../i18n/index.ts";
import type { LoomDaemonStartResult } from "./snapshotTypes.ts";
import { createOtterCanvasPreviewLoader } from "../otterCanvasPreviewLoader.ts";

const MAX_DAEMON_JSON_RESPONSE_BYTES = 16 * 1024 * 1024;
const MAX_DAEMON_ERROR_DETAIL_CHARS = 2_048;

export const trimTrailingSlash = (value: string) => value.replace(/\/+$/, "");

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const daemonErrorMessage = (payload: unknown): string | null => {
  if (!isRecord(payload)) return null;
  const nestedError = payload.error;
  if (isRecord(nestedError)) {
    const message = nestedError.message;
    if (typeof message === "string" && message.trim().length > 0) {
      return message.trim().slice(0, MAX_DAEMON_ERROR_DETAIL_CHARS);
    }
  }
  for (const key of ["message", "detail"]) {
    const message = payload[key];
    if (typeof message === "string" && message.trim().length > 0) {
      return message.trim().slice(0, MAX_DAEMON_ERROR_DETAIL_CHARS);
    }
  }
  return null;
};

const oversizedResponse = (path: string, source: Pick<ReadableStream, "cancel"> | null): Error => {
  // Cancel the stream before taking a reader, or its owner once locked. A slow
  // or broken upstream cancellation must not delay or replace the size error.
  void source?.cancel().catch(() => {});
  return new Error(uiFormat("shell.transport.responseTooLarge", {
    path,
    maxBytes: MAX_DAEMON_JSON_RESPONSE_BYTES,
  }));
};

const readBoundedResponseText = async (response: Response, path: string): Promise<string> => {
  const declaredLength = response.headers.get("content-length");
  if (declaredLength && /^\d+$/.test(declaredLength)) {
    const parsedLength = Number(declaredLength);
    if (!Number.isSafeInteger(parsedLength) || parsedLength > MAX_DAEMON_JSON_RESPONSE_BYTES) {
      throw oversizedResponse(path, response.body);
    }
  }

  if (!response.body) return "";
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let totalBytes = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      totalBytes += value.byteLength;
      if (totalBytes > MAX_DAEMON_JSON_RESPONSE_BYTES) {
        throw oversizedResponse(path, reader);
      }
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }

  if (chunks.length === 1) return new TextDecoder().decode(chunks[0]);
  const bytes = new Uint8Array(totalBytes);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return new TextDecoder().decode(bytes);
};

const daemonResponseError = async (response: Response, path: string): Promise<Error> => {
  let detail: string | null = null;
  try {
    detail = daemonErrorMessage(JSON.parse(await readBoundedResponseText(response, path)));
  } catch {
    // Preserve the HTTP status when an error response has no JSON body.
  }
  return new Error(
    detail
      ? uiFormat("shell.transport.httpErrorWithDetail", { path, status: response.status, detail })
      : uiFormat("shell.transport.httpError", { path, status: response.status }),
  );
};

const responseJson = async <T>(response: Response, path: string): Promise<T> => {
  if (!response.ok) {
    throw await daemonResponseError(response, path);
  }
  if (response.status === 204) {
    return null as T;
  }
  return JSON.parse(await readBoundedResponseText(response, path)) as T;
};

export const readJson = async <T>(
  baseUrl: string,
  path: string,
  signal?: AbortSignal,
): Promise<T> => {
  const response = await fetch(`${trimTrailingSlash(baseUrl)}${path}`, {
    credentials: "same-origin",
    headers: {
      Accept: "application/json",
    },
    signal,
  });

  return await responseJson<T>(response, path);
};

export const errorMessage = (error: unknown): string => {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  return uiText("shell.error.daemonUnreachable");
};

export async function startLoomDaemon(): Promise<LoomDaemonStartResult> {
  return await invoke<LoomDaemonStartResult>("start_loom_daemon");
}

export const invokeJsonViaTauri = async <T>(
  command: string,
  args: Record<string, unknown>,
): Promise<T> => {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw new Error(errorMessage(error));
  }
};

const getJsonViaTauri = async <T>(baseUrl: string, path: string): Promise<T> => {
  return await invokeJsonViaTauri<T>("get_loom_daemon_json", { baseUrl, path });
};

const postJsonViaTauri = async <T>(baseUrl: string, path: string, body: unknown): Promise<T> => {
  return await invokeJsonViaTauri<T>("post_loom_daemon_json", { baseUrl, path, body });
};

const putJsonViaTauri = async <T>(baseUrl: string, path: string, body: unknown): Promise<T> => {
  return await invokeJsonViaTauri<T>("put_loom_daemon_json", { baseUrl, path, body });
};

const deleteJsonViaTauri = async <T>(baseUrl: string, path: string, body?: unknown): Promise<T> => {
  return await invokeJsonViaTauri<T>("delete_loom_daemon_json", { baseUrl, path, ...(body === undefined ? {} : { body }) });
};

export const getJson = async <T>(baseUrl: string, path: string, signal?: AbortSignal): Promise<T> => {
  if (isTauri()) {
    // Native IPC cannot be interrupted; discard its result if the subscriber left.
    signal?.throwIfAborted();
    const result = await getJsonViaTauri<T>(baseUrl, path);
    signal?.throwIfAborted();
    return result;
  }
  return await readJson<T>(baseUrl, path, signal);
};

export async function getLoomDaemonJson<T>(baseUrl: string, path: string): Promise<T> {
  return await getJson<T>(baseUrl, path);
}

// Native reads return validated bytes. Only the live UI subscriber owns a Blob
// URL; canceled/queued work must not create one. Browsers keep their scoped URL.
const previewLoader = createOtterCanvasPreviewLoader(readOtterCanvasPreview);

export function loadOtterCanvasPreview(baseUrl: string, path: string, signal?: AbortSignal): Promise<string | ArrayBuffer> {
  return previewLoader.load(baseUrl, path, signal);
}

async function readOtterCanvasPreview(baseUrl: string, path: string): Promise<string | ArrayBuffer> {
  if (isTauri()) {
    const bytes = await invoke<unknown>("read_otter_canvas_preview", { baseUrl, path });
    if (!(bytes instanceof ArrayBuffer)) throw new Error("Invalid native raster response");
    return bytes;
  }

  // Browser previews may use a direct URL, but only for the daemon-owned preview route.
  if (!path.startsWith("/v1/hook-bridge/canvas/nodes/")) {
    throw new Error(uiText("otter.preview.outsideRoute"));
  }
  const normalizedBaseUrl = baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`;
  const base = new URL(normalizedBaseUrl);
  const preview = new URL(path, base);
  if (
    preview.origin !== base.origin
    || !preview.pathname.startsWith("/v1/hook-bridge/canvas/nodes/")
    || !preview.pathname.endsWith("/preview")
  ) {
    throw new Error(uiText("otter.preview.outsideRoute"));
  }
  return preview.toString();
}

export const postJson = async <T>(baseUrl: string, path: string, body: unknown, signal?: AbortSignal): Promise<T> => {
  if (isTauri()) {
    signal?.throwIfAborted();
    const result = await postJsonViaTauri<T>(baseUrl, path, body);
    signal?.throwIfAborted();
    return result;
  }
  const response = await fetch(`${trimTrailingSlash(baseUrl)}${path}`, {
    method: "POST",
    signal,
    credentials: "same-origin",
    headers: {
      Accept: "application/json",
      "Content-Type": "application/json",
    },
    body: JSON.stringify(body ?? {}),
  });

  return await responseJson<T>(response, path);
};

export const putJson = async <T>(baseUrl: string, path: string, body: unknown): Promise<T> => {
  if (isTauri()) {
    return await putJsonViaTauri<T>(baseUrl, path, body);
  }
  const response = await fetch(`${trimTrailingSlash(baseUrl)}${path}`, {
    method: "PUT",
    credentials: "same-origin",
    headers: {
      Accept: "application/json",
      "Content-Type": "application/json",
    },
    body: JSON.stringify(body ?? {}),
  });

  return await responseJson<T>(response, path);
};

export const deleteJson = async <T>(baseUrl: string, path: string, body?: unknown): Promise<T> => {
  if (isTauri()) {
    return await deleteJsonViaTauri<T>(baseUrl, path, body);
  }
  const response = await fetch(`${trimTrailingSlash(baseUrl)}${path}`, {
    method: "DELETE",
    credentials: "same-origin",
    headers: {
      Accept: "application/json",
      ...(body === undefined ? {} : { "Content-Type": "application/json" }),
    },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });

  return await responseJson<T>(response, path);
};
