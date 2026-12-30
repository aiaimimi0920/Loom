// Only hand off encoded native bytes between mounts in one canvas layer. Never
// retain an image element, object URL or browser HTTP response here.
const MAX_BYTES = 8 * 1024 * 1024;
const MAX_ENTRIES = 128;
const RETAIN_MS = 5000;
const VERSIONED_PATH = /^\/v1\/hook-bridge\/canvas\/nodes\/[^/?#]+\/preview\?(?:target=[^&#]+&)?v=[a-f0-9]{16}$/;

interface Entry {
  blob: Blob;
  expires: number;
  timer: ReturnType<typeof setTimeout>;
}

export function createPreviewStash(now = () => performance.now()) {
  const entries = new Map<string, Entry>();
  let bytes = 0;
  let generation = 0;

  function remove(path: string) {
    const entry = entries.get(path);
    if (entry) {
      clearTimeout(entry.timer);
      entries.delete(path);
      bytes -= entry.blob.size;
    }
    return entry;
  }

  function reset() {
    generation++;
    for (const key of entries.keys()) remove(key);
  }

  function acquire(path: string) {
    if (path.length > 2048 || !VERSIONED_PATH.test(path)) return null;
    const scope = generation;
    const entry = remove(path);
    // Background windows may resume before overdue timers fire.
    const deadline = entry && entry.expires > now() ? entry.expires : undefined;
    return {
      blob: deadline ? entry?.blob : undefined,
      release(blob: Blob) {
        if (scope !== generation || !blob.size || blob.size > MAX_BYTES) return;
        // Repeated pans must not extend the original handoff window indefinitely.
        const time = now();
        const expires = deadline ?? time + RETAIN_MS;
        if (expires <= time) return;
        remove(path);
        while (entries.size >= MAX_ENTRIES || bytes + blob.size > MAX_BYTES) {
          remove(entries.keys().next().value!);
        }
        const timer = setTimeout(() => { remove(path); }, expires - time);
        entries.set(path, { blob, expires, timer });
        bytes += blob.size;
      },
    };
  }

  return { acquire, reset };
}

export type PreviewStash = ReturnType<typeof createPreviewStash>;
