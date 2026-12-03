// Only periodic presentation reads belong here. Commands, subscriptions and save queues
// must continue to run even when the workbench is not being displayed.
let nativeVisible = true;
const listeners = new Set<() => void>();

export function setNativeDisplayVisible(visible: boolean): void {
  if (nativeVisible === visible) return;
  nativeVisible = visible;
  for (const listener of listeners) listener();
}

function observeDisplay(sync: (visible: boolean) => void): () => void {
  let previous: boolean | undefined;
  const update = () => {
    const visible = nativeVisible && !document.hidden;
    if (previous === visible) return;
    previous = visible;
    sync(visible);
  };
  listeners.add(update);
  document.addEventListener("visibilitychange", update);
  update();
  return () => {
    listeners.delete(update);
    document.removeEventListener("visibilitychange", update);
  };
}

export function startDisplayPolling(read: () => void, ms: number, initial?: () => void): () => void {
  let interval: number | undefined;
  let started = document.hidden || !nativeVisible;
  const stop = observeDisplay(visible => {
    if (!visible) {
      if (interval !== undefined) window.clearInterval(interval);
      interval = undefined;
      return;
    }
    if (interval !== undefined) return;
    interval = window.setInterval(read, ms);
    if (started) read(); // Catch up immediately on restoration; never replay missed ticks.
    else initial?.();
    started = true;
  });
  return () => {
    stop();
    if (interval !== undefined) window.clearInterval(interval);
  };
}

// These reads historically waited a full delay *after* each response. A slow daemon must not
// accumulate requests; if restored mid-read, coalesce all missed refreshes into just one.
export function startSerialDisplayPolling(read: () => Promise<void>, delay: number): () => void {
  let timer: number | undefined;
  let visible = false, running = false, refresh = false;
  async function poll() {
    if (!visible || running) return;
    running = true;
    refresh = false;
    try { await read(); }
    finally {
      running = false;
      if (visible) {
        if (refresh) void poll();
        else timer = window.setTimeout(poll, delay);
      }
    }
  }
  const stop = observeDisplay(next => {
    visible = next;
    window.clearTimeout(timer);
    if (next) { refresh = true; void poll(); }
  });
  return () => { visible = false; stop(); window.clearTimeout(timer); };
}
