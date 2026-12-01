// Manages live desktop target discovery (devices + virtual desktops) and target-scoped canvas polling.

import { useEffect, useRef, useState } from "react";
import { HOOK_CANVAS_POLL_INTERVAL_MS } from "../app/appShell.tsx";
import {
  DEFAULT_LIVE_CANVAS_TARGET,
  keepNewestOtterCanvasSnapshot,
  listOtterCanvasSources,
  readOtterCanvasSnapshot,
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
  const [targetedSnapshot, setTargetedSnapshot] = useState<OtterCanvasSnapshot | null>(null);
  const targetGeneration = useRef(0);

  const isDefaultTarget = selectedLiveTarget === DEFAULT_LIVE_CANVAS_TARGET;

  useEffect(() => {
    let cancelled = false;
    const loadSources = async () => {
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
    };
    void loadSources();
    if (!isLive) {
      return () => {
        cancelled = true;
      };
    }
    const timer = window.setInterval(() => void loadSources(), SOURCES_POLL_INTERVAL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [baseUrl, isLive]);

  useEffect(() => {
    const generation = ++targetGeneration.current;
    if (!isLive || isDefaultTarget) {
      setTargetedSnapshot(null);
      return;
    }
    setTargetedSnapshot(null);
    const loadTargetSnapshot = async () => {
      try {
        const next = await readOtterCanvasSnapshot(baseUrl, selectedLiveTarget);
        if (targetGeneration.current === generation) {
          setTargetedSnapshot((previous) => keepNewestOtterCanvasSnapshot(previous, next));
        }
      } catch {
        // Retain prior snapshot across transient poll misses.
      }
    };
    void loadTargetSnapshot();
    const timer = window.setInterval(() => void loadTargetSnapshot(), HOOK_CANVAS_POLL_INTERVAL_MS);
    return () => {
      targetGeneration.current += 1;
      window.clearInterval(timer);
    };
  }, [baseUrl, isDefaultTarget, isLive, selectedLiveTarget]);

  const effectiveLiveSnapshot = isDefaultTarget ? defaultLiveSnapshot : targetedSnapshot;

  return {
    liveDevices,
    liveDesktops,
    selectedLiveTarget,
    setSelectedLiveTarget,
    effectiveLiveSnapshot,
  };
}
