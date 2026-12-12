// Manages live desktop target discovery (devices + virtual desktops) and target-scoped canvas polling.

import { useEffect, useState } from "react";
import { HOOK_CANVAS_POLL_INTERVAL_MS } from "../app/appShell.tsx";
import { createSingleFlightGate } from "../../services/latestRequest.ts";
import { startDisplayPolling } from "../../services/displayPolling.ts";
import {
  createOtterCanvasReader,
  DEFAULT_LIVE_CANVAS_TARGET,
  listOtterCanvasSources,
  updateOwnedCanvasSnapshot,
  type OwnedCanvasSnapshot,
  type OtterCanvasDesktopSource,
  type OtterCanvasDeviceSource,
  type OtterCanvasSnapshot,
} from "../../services/otterCanvas.ts";

const SOURCES_POLL_INTERVAL_MS = 4000;

export function useOtterCanvasLiveTarget({
  baseUrl,
  isLive,
  defaultLiveSnapshot,
}: {
  baseUrl: string;
  isLive: boolean;
  defaultLiveSnapshot: OtterCanvasSnapshot | null;
}) {
  const [liveDevices, setLiveDevices] = useState<OtterCanvasDeviceSource[]>([]);
  const [liveDesktops, setLiveDesktops] = useState<OtterCanvasDesktopSource[]>([]);
  const [selectedLiveTarget, setSelectedLiveTarget] = useState(DEFAULT_LIVE_CANVAS_TARGET);
  const [targetedSnapshot, setTargetedSnapshot] = useState<OwnedCanvasSnapshot | null>(null);

  const isDefaultTarget = selectedLiveTarget === DEFAULT_LIVE_CANVAS_TARGET;
  const targetOwner = JSON.stringify([baseUrl, selectedLiveTarget]);

  useEffect(() => {
    let cancelled = false;
    const flight = createSingleFlightGate();
    const loadSources = () => flight.run(async () => {
      if (cancelled) return;
      try {
        const next = await listOtterCanvasSources(baseUrl);
        if (cancelled) return;
        setLiveDevices(next.devices);
        setLiveDesktops(next.desktops);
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
    if (!isLive) {
      void loadSources();
      return () => {
        cancelled = true;
      };
    }
    const stop = startDisplayPolling(loadSources, SOURCES_POLL_INTERVAL_MS, loadSources);
    return () => {
      cancelled = true;
      stop();
    };
  }, [baseUrl, isLive]);

  useEffect(() => {
    if (!isLive || isDefaultTarget) return;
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
  }, [baseUrl, isDefaultTarget, isLive, selectedLiveTarget, targetOwner]);

  const effectiveLiveSnapshot = isDefaultTarget ? defaultLiveSnapshot :
    targetedSnapshot?.owner === targetOwner ? targetedSnapshot.snapshot : null;

  return {
    liveDevices,
    liveDesktops,
    selectedLiveTarget,
    setSelectedLiveTarget,
    effectiveLiveSnapshot,
  };
}
