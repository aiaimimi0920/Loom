// Only periodic presentation reads belong here. Commands, subscriptions and save queues
// must continue to run even when the workbench is not being displayed.
let nativeVisible = true;
const listeners = new Set<() => void>();

export function setNativeDisplayVisible(visible: boolean): void {
  if (nativeVisible === visible) return;
  nativeVisible = visible;
  for (const listener of listeners) listener();
}

export function startDisplayPolling(read: () => void, ms: number, initial?: () => void): () => void {
  let interval: number | undefined;
  let started = false;
  const sync = () => {
    if (document.hidden || !nativeVisible) {
      if (interval !== undefined) window.clearInterval(interval);
      interval = undefined;
      return;
    }
    if (interval !== undefined) return;
    interval = window.setInterval(read, ms);
    if (started) read(); // Catch up immediately on restoration; never replay missed ticks.
    else initial?.();
    started = true;
  };
  // A poll mounted while hidden needs a catch-up even if its owner already did an initial read.
  started = document.hidden || !nativeVisible;
  listeners.add(sync);
  document.addEventListener("visibilitychange", sync);
  sync();
  return () => {
    listeners.delete(sync);
    document.removeEventListener("visibilitychange", sync);
    if (interval !== undefined) window.clearInterval(interval);
  };
}
