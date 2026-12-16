import { useEffect, useState } from "react";
import { useUiText } from "../../../i18n/index.ts";
import {
  getImageConfig, saveImageAccess, type ImageChannel, type ImageConfig,
} from "../../../services/loomApi/aiImages";
import { errorMessage } from "../../../services/loomApi/transport";

type Draft = {
  channel: ImageChannel;
  model: string;
  polishModel: string;
  devices?: { origin: string; selected: string[]; added: Set<string> };
};

const staleGrant = new Error("Image grant changed");

function failureKey(error: unknown) {
  if (error === staleGrant) return "settings.images.stale";
  const message = errorMessage(error);
  if (message.includes("local_only")) return "settings.images.local_only";
  if (/\b409\b/.test(message)) return "settings.images.stale";
  if (/\b40[13]\b/.test(message)) return "settings.images.forbidden";
  return "settings.images.writeFailed";
}

export function useGatewayImageGrant(baseUrl: string, online: boolean, slot: ImageChannel) {
  const { t } = useUiText();
  const [config, setConfig] = useState<ImageConfig>();
  const [edit, setEdit] = useState<Draft>();
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [session, setSession] = useState<AbortSignal>();
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    setSession(controller.signal);
    setConfig(undefined);
    setEdit(undefined);
    setError("");
    setLoading(online);
    if (online) {
      void getImageConfig(baseUrl, controller.signal).then((next) => {
        if (!controller.signal.aborted) setConfig(next);
      }, () => {
        if (!controller.signal.aborted) setError("settings.images.loadFailed");
      }).finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    }
    return () => controller.abort();
  }, [baseUrl, online, attempt]);

  useEffect(() => setEdit(undefined), [slot]);
  const saved = config?.granted && config.channel === slot ? config : undefined;
  const owns = Boolean(saved);
  const draft: Draft = edit?.channel === slot ? edit : {
    channel: slot,
    model: saved?.model ?? "",
    polishModel: saved?.polishModel ?? "",
  };
  const polish = draft.polishModel.trim();
  const validPolish = !draft.polishModel ||
    (polish.length > 0 && polish.length <= 256 && !/\p{Cc}/u.test(draft.polishModel));

  function devicesFor(origin: string | null) {
    if (!origin || !config) return [];
    if (draft.devices?.origin === origin) return draft.devices.selected;
    if (!owns || !config.enabled || config.baseUrl !== origin) return [];
    const visible = new Set(config.devices.map(({ deviceId }) => deviceId));
    return config.allowedDeviceIds.filter((id) => visible.has(id));
  }

  function selectDevices(origin: string, selected: string[]) {
    if (selected.length > 128) {
      setError("settings.images.deviceLimit");
      return;
    }
    if (error === "settings.images.deviceLimit") setError("");
    const before = new Set(devicesFor(origin));
    const previous = draft.devices?.origin === origin ? draft.devices.added : undefined;
    const added = new Set(selected.filter((id) => !before.has(id) || previous?.has(id)));
    setEdit({ ...draft, devices: { origin, selected, added } });
  }

  // A gateway write can invalidate either slot's management ID. Never reuse the pre-save ID.
  async function synchronize(action: "refresh" | "save" | "revoke", origin?: string, model = draft.model) {
    // Capture the session that started the gateway write, not a later connection's controller.
    if (!session || session.aborted) throw new Error(t("settings.images.writeFailed"));
    let writing = false;
    try {
      let latest = await getImageConfig(baseUrl, session);
      session.throwIfAborted();
      if (action === "save" && model) {
        // A nonce rotation is expected. A concurrent revocation or owner change is not.
        if (!origin || latest.origins[slot] !== origin || !validPolish || !config ||
            latest.granted !== config.granted || (latest.granted &&
              (latest.channel !== config.channel || latest.model !== config.model))) {
          setConfig(latest);
          throw staleGrant;
        }
        const visible = new Set(latest.devices.map(({ deviceId }) => deviceId));
        const retained = new Set(latest.enabled && latest.channel === slot && latest.baseUrl === origin
          ? latest.allowedDeviceIds : []);
        const added = draft.devices?.origin === origin ? draft.devices.added : undefined;
        const allowedDeviceIds = devicesFor(origin).filter((id) =>
          visible.has(id) && (retained.has(id) || added?.has(id)));
        if (allowedDeviceIds.length > 128) throw Error("Invalid device count");
        writing = true;
        latest = await saveImageAccess(baseUrl, latest, {
          channel: slot, model, polishModel: polish, timeoutSeconds: latest.timeoutSeconds || 180,
          allowLocalAdmin: true, allowedDeviceIds,
        });
      } else if (action !== "refresh" && owns && latest.granted && latest.channel === slot) {
        writing = true;
        latest = await saveImageAccess(baseUrl, latest, null);
      }
      if (!session.aborted) {
        setConfig(latest);
        if (action !== "refresh") setEdit(undefined);
        setError("");
      }
    } catch (reason) {
      const key = failureKey(reason);
      // An interrupted PUT may have committed. Reconcile from the daemon, never from the draft.
      if (!session.aborted && writing) {
        try {
          const current = await getImageConfig(baseUrl, session);
          if (!session.aborted) setConfig(current);
        } catch {
          if (!session.aborted) setConfig(undefined);
        }
      } else if (!session.aborted && reason !== staleGrant) {
        setConfig(undefined);
      }
      if (!session.aborted) {
        setError(key);
        setEdit(undefined);
      }
      // The parent runner must not announce success or reveal raw diagnostics.
      throw new Error(t(key));
    }
  }

  return {
    config, error, loading, owns, draft, validPolish, devicesFor, selectDevices, synchronize,
    reload: () => setAttempt((value) => value + 1),
    selectModel: (model: string) => setEdit(model ? { ...draft, model } : { channel: slot, model: "", polishModel: "" }),
    setPolish: (polishModel: string) => setEdit({ ...draft, polishModel }),
  };
}
