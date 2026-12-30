// Refreshes are read-only and cancelable. Commands can only start from an explicit UI event.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { startSerialDisplayPolling } from "../../../services/displayPolling";
import { orchUpdating, type OrchCommand, type OrchSnapshot } from "../../../services/loomApi/orchStatus";
import { otterConfirmed } from "../../../services/loomApi/orchOtter";
import { orchFailure, OrchRequestError, readOrch, submitOrch } from "../../../services/loomApi/orchUplink";

interface PanelState {
  view?: OrchSnapshot;
  issue?: string;
  busy?: "refresh" | OrchCommand["kind"];
}

function refreshDelay(view?: OrchSnapshot) {
  const c = view?.compute;
  if (c && (orchUpdating(c) || ["preparing", "starting", "stopping", "reconnecting"].includes(c.status))) return 1600;
  if (view?.otter?.devices.some(d => ["preparing", "installing", "connecting", "updating"].includes(d.status))) return 1600;
  if (view?.otter?.devices.some(d => d.status === "awaiting_consent")) return 4000;
  return view?.status === "enrolled" ? 4000 : 15000;
}

export function useOrchCompute(baseUrl: string) {
  const [state, setState] = useState<PanelState>({});
  const active = useRef<AbortController | null>(null);
  const latest = useRef<OrchSnapshot | undefined>(undefined);
  const pending = useRef(false);
  const mounted = useRef(false);

  useLayoutEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      active.current?.abort();
      active.current = null;
    };
  }, [baseUrl]);

  const run = useCallback(async (mode: "poll" | "refresh" | OrchCommand, expected?: OrchSnapshot) => {
    if (!mounted.current || pending.current || (mode === "poll" && active.current)) return;
    if (expected && latest.current !== expected) return;
    active.current?.abort();
    const request = new AbortController();
    active.current = request;
    const { signal } = request;
    const action = typeof mode === "object" ? mode : undefined;
    if (mode !== "poll") {
      pending.current = true;
      setState({ view: latest.current, busy: action?.kind ?? "refresh" });
    }
    try {
      if (action && expected) await submitOrch(baseUrl, expected, action, signal);
      const view = await readOrch(baseUrl, signal);
      signal.throwIfAborted();
      if (latest.current && latest.current.owner !== view.owner && action?.kind !== "connect" && action?.kind !== "disconnect") {
        throw new OrchRequestError("changed");
      }
      if (action?.kind === "otter-compute" && !otterConfirmed(view.otter, action)) throw new OrchRequestError("unconfirmed");
      latest.current = view;
      setState({ view });
    } catch (error) {
      if (signal.aborted) return;
      // Discard every stale draft and require a fresh read. Never retry an unconfirmed write.
      latest.current = undefined;
      setState({ issue: orchFailure(error, action ? "unconfirmed" : "read") });
    } finally {
      if (active.current === request) {
        active.current = null;
        pending.current = false;
      }
    }
  }, [baseUrl]);

  const delay = refreshDelay(state.view);
  useEffect(() => {
    if (state.issue) return;
    return startSerialDisplayPolling(() => run("poll"), delay);
  }, [delay, run, state.issue]);

  return {
    ...state,
    refresh: () => void run("refresh"),
    submit: (action: OrchCommand) => { if (state.view) void run(action, state.view); },
  };
}
