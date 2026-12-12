import { useEffect, useRef, useState } from "react";
import {
  discoverImageModels,
  getImageConfig,
  imageAccess,
  type ImageAccess,
  type ImageChannel,
  type ImageConfig,
  saveImageAccess,
} from "../../../services/loomApi/aiImages";
import { errorMessage } from "../../../services/loomApi/transport";

type Action = "load" | "discover" | "save" | "revoke";

// Keep raw transport details (including possible upstream text) out of notifications.
function failureKey(action: Action, error: unknown) {
  const message = errorMessage(error);
  const status = message.match(/\b(401|403|409)\b/)?.[1];
  if (message.includes("local_only")) return "settings.images.local_only";
  if (message.includes("image_gateway_rate_limited")) return "settings.images.rateLimited";
  if (message.includes("image_timeout")) return "settings.images.probeTimedOut";
  if (status === "401" || message.includes("image_gateway_unauthenticated")) return "settings.images.unauthorized";
  if (status === "403" || message.includes("image_gateway_forbidden")) return "settings.images.forbidden";
  if (status === "409") return "settings.images.stale";
  if (action === "discover") return "settings.images.probeFailed";
  if (action === "load") return "settings.images.loadFailed";
  return "settings.images.writeFailed";
}

export function useImageAccess(baseUrl: string) {
  const [config, setConfig] = useState<ImageConfig>();
  const [draft, setDraft] = useState<ImageAccess>();
  const [models, setModels] = useState<string[]>();
  const [busy, setBusy] = useState<Action | null>("load");
  const [error, setError] = useState("");
  const active = useRef<{ action: Action; request: AbortController } | null>(null);

  function apply(next: ImageConfig) {
    setConfig(next);
    setDraft(imageAccess(next));
    setModels(undefined);
  }

  async function run(action: Action, request: (signal: AbortSignal) => Promise<void>) {
    // Revocation must not wait on a remote model list. A PUT, unlike a probe, can't be recalled.
    if (active.current && !(action === "revoke" && active.current.action === "discover")) return;
    active.current?.request.abort();
    const controller = new AbortController();
    active.current = { action, request: controller };
    setBusy(action);
    setError("");
    try {
      await request(controller.signal);
    } catch (reason) {
      if (!controller.signal.aborted) setError(failureKey(action, reason));
    } finally {
      if (!controller.signal.aborted) {
        active.current = null;
        setBusy(null);
      }
    }
  }

  const reload = () => run("load", async (signal) => {
    setConfig(undefined);
    setDraft(undefined);
    setModels(undefined);
    const next = await getImageConfig(baseUrl, signal);
    if (!signal.aborted) apply(next);
  });

  useEffect(() => {
    void reload();
    return () => {
      active.current?.request.abort();
      active.current = null;
    };
  }, [baseUrl]);

  const discover = () => run("discover", async (signal) => {
    if (!draft) return;
    setModels(undefined);
    const list = await discoverImageModels(baseUrl, draft.channel, signal);
    if (!signal.aborted) setModels(list);
  });

  const canGrant = Boolean(
    draft && config?.origins[draft.channel] && models?.includes(draft.model) &&
    error !== "settings.images.stale" && error !== "settings.images.writeFailed" &&
    draft.allowedDeviceIds.length <= 128 &&
    (draft.allowLocalAdmin || draft.allowedDeviceIds.length) && draft.operations.length &&
    Number.isInteger(draft.timeoutSeconds) && draft.timeoutSeconds >= 1 && draft.timeoutSeconds <= 300,
  );
  const persist = (revoke: boolean) => run(revoke ? "revoke" : "save", async (signal) => {
    if (!config || !draft || (!revoke && !canGrant)) return;
    const next = await saveImageAccess(baseUrl, config, revoke ? null : draft);
    if (!signal.aborted) apply(next);
  });

  function changeChannel(channel: ImageChannel) {
    if (!config || !draft || channel === draft.channel) return;
    setDraft(imageAccess(config, channel, channel === config.channel ? config.model : ""));
    setModels(undefined);
    setError("");
  }

  function changeModel(model: string) {
    if (!config || !draft || !models?.includes(model)) return;
    setDraft({ ...imageAccess(config, draft.channel, model), timeoutSeconds: draft.timeoutSeconds });
  }

  return {
    config, draft, setDraft, models, busy, error, reload, discover, changeChannel, changeModel, canGrant, persist,
  };
}
