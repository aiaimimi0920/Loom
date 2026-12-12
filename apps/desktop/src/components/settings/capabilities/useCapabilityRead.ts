// Each service-scoped resource owns its retry and cancellation. A previous value
// may stay visible during recovery, but is never evidence for a new write.
import { useCallback, useLayoutEffect, useRef, useState } from "react";

type ReadState<T> = { phase: "loading" | "ready" | "failed"; value?: T };

export function useCapabilityRead<T>(
  baseUrl: string,
  read: (baseUrl: string, signal: AbortSignal) => Promise<T>,
) {
  const [state, setState] = useState<ReadState<T>>({ phase: "loading" });
  const active = useRef<AbortController | null>(null);
  const retry = useCallback(async () => {
    active.current?.abort();
    const request = new AbortController();
    active.current = request;
    setState(({ value }) => ({ phase: "loading", value }));
    try {
      const value = await read(baseUrl, request.signal);
      if (request.signal.aborted) return;
      setState({ phase: "ready", value });
      return value;
    } catch {
      if (!request.signal.aborted) setState(({ value }) => ({ phase: "failed", value }));
    }
  }, [baseUrl, read]);

  useLayoutEffect(() => {
    void retry();
    return () => active.current?.abort();
  }, [retry]);
  return { ...state, retry };
}
