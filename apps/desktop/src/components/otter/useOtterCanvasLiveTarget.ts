// Manages live desktop target discovery (devices + virtual desktops) and target-scoped canvas polling.

import { useEffect, useState } from "react";
import { HOOK_CANVAS_POLL_INTERVAL_MS } from "../app/appShell.tsx";
import { createSingleFlightGate } from "../../services/latestRequest.ts";
import { startDisplayPolling } from "../../services/displayPolling.ts";
import {
  createOtterCanvasReader,
  DEFAULT_LIVE_CANVAS_TARGET,
  listOtterCanvasSources,
  sameOtterCanvasSources,
  updateOwnedCanvasSnapshot,
  type OwnedCanvasSnapshot,
  type OtterCanvasSnapshot,
  type OtterCanvasSourcesResponse,
} from "../../services/otterCanvas.ts";

const SOURCES_POLL_INTERVAL_MS = 4000;

export function useOtterCanvasLiveTarget({
  baseUrl,
  isLive,
  online,
  refreshDefaultCanvas,
  defaultLiveSnapshot,
}: {
  baseUrl: string;
  isLive: boolean;
  online: boolean;
  refreshDefaultCanvas?: () => void;
  defaultLiveSnapshot: OtterCanvasSnapshot | null;
}) {
  const [sources, setSources] = useState<OtterCanvasSourcesResponse>({ devices: [], desktops: [] });
  const [selectedLiveTarget, setSelectedLiveTarget] = useState(DEFAULT_LIVE_CANVAS_TARGET);
  const [targetedSnapshot, setTargetedSnapshot] = useState<OwnedCanvasSnapshot | null>(null);

  const isDefaultTarget = selectedLiveTarget === DEFAULT_LIVE_CANVAS_TARGET;
  const polling = isLive && online;
  const targetOwner = JSON.stringify([baseUrl, selectedLiveTarget]);

  useEffect(() => {
    if (!polling) return;
    let cancelled = false;
    const flight = createSingleFlightGate();
    const loadSources = () => flight.run(async () => {
      if (cancelled) return;
      try {
        const next = await listOtterCanvasSources(baseUrl);
        if (cancelled) return;
        setSources(previous => sameOtterCanvasSources(previous, next) ? previous : next);
        setSelectedLiveTarget((current) => {
          if (current === DEFAULT_LIVE_CANVAS_TARGET) return current;
          const stillExists =
            next.devices.some((device) => device.id === current) ||
            next.desktops.some((desktop) => desktop.id === current);
          return stillExists ? current : DEFAULT_LIVE_CANVAS_TARGET;
        });
      } catch {
        // Keep last confirmed sources on transient read errors.
      }
    });
    const stop = startDisplayPolling(loadSources, SOURCES_POLL_INTERVAL_MS, loadSources);
    return () => {
      cancelled = true;
      stop();
    };
  }, [baseUrl, polling]);

  // Position and image edits do not always broadcast. Only poll the target on screen.
  useEffect(() => {
    if (!polling || !isDefaultTarget || !refreshDefaultCanvas) return;
    return startDisplayPolling(refreshDefaultCanvas, HOOK_CANVAS_POLL_INTERVAL_MS, refreshDefaultCanvas);
  }, [polling, isDefaultTarget, refreshDefaultCanvas]);

  useEffect(() => {
    if (!polling || isDefaultTarget) return;
    let cancelled = false;
    const flight = createSingleFlightGate();
    const reader = createOtterCanvasReader(baseUrl, selectedLiveTarget);
    setTargetedSnapshot(null);
    const loadTargetSnapshot = () => flight.run(async () => {
      if (cancelled) return;
      try {
        const next = await reader.read();
        if (next && !cancelled) {
          setTargetedSnapshot((previous) => updateOwnedCanvasSnapshot(previous, targetOwner, next));
        }
      } catch {
        // Retain prior snapshot across transient poll misses.
      }
    });
    const stop = startDisplayPolling(loadTargetSnapshot, HOOK_CANVAS_POLL_INTERVAL_MS, loadTargetSnapshot);
    return () => {
      cancelled = true;
      stop();
    };
  }, [baseUrl, isDefaultTarget, polling, selectedLiveTarget, targetOwner]);

  const effectiveLiveSnapshot = isDefaultTarget ? defaultLiveSnapshot :
    targetedSnapshot?.owner === targetOwner ? targetedSnapshot.snapshot : null;

  return {
    liveDevices: sources.devices,
    liveDesktops: sources.desktops,
    isDefaultTarget,
    selectedLiveTarget,
    setSelectedLiveTarget,
    effectiveLiveSnapshot,
  };
}
