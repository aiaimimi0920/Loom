// Size hints are for presentation only. Native transport still authenticates
// and checks the raster; the browser decoder remains responsible for pixels.
const EDGE = 256;
const MAX_ACTIVE = 2;
const dimensions = new WeakMap<Blob, { width: number; height: number }>();

export function fitsThumbnail(width: number, height: number, pixelRatio: number) {
  return pixelRatio > 0 && Math.max(24, width, height) * pixelRatio <= EDGE;
}

export function pngThumbnailSize(bytes: ArrayBuffer) {
  const view = new DataView(bytes);
  if (bytes.byteLength < 45 || view.getUint32(0) !== 0x89504e47 || view.getUint32(4) !== 0x0d0a1a0a ||
      view.getUint32(8) !== 13 || view.getUint32(12) !== 0x49484452) return null;
  const width = view.getUint32(16), height = view.getUint32(20);
  const longest = Math.max(width, height);
  if (width * height < 1024 ** 2 || width * height > 16 * 1024 ** 2 || longest > 8192 ||
      Math.min(width, height) * 16 < longest) return null;

  // Skip chunk payloads, including IDAT. Don't flatten animated PNG or apply
  // unrotated dimensions to an image with orientation metadata.
  let data = false;
  let offset = 33;
  for (let i = 0; i < 1024 && offset + 12 <= bytes.byteLength; i++) {
    const length = view.getUint32(offset);
    const type = view.getUint32(offset + 4);
    offset += length + 12;
    if (offset > bytes.byteLength || type === 0x6163544c || type === 0x65584966) return null; // acTL, eXIf
    if (type === 0x49444154 && length) data = true; // IDAT
    if (type === 0x49454e44) { // IEND
      if (!data || length || offset !== bytes.byteLength) return null;
      return { width: Math.round(width * EDGE / longest), height: Math.round(height * EDGE / longest) };
    }
  }
  return null;
}

export function nativePreviewBlob(bytes: ArrayBuffer) {
  const blob = new Blob([bytes], { type: "application/octet-stream" });
  // The same encoded Blob may return from the offscreen stash. Don't read it
  // back into a second ArrayBuffer or pin it after the layer releases it.
  const size = pngThumbnailSize(bytes);
  if (size) dimensions.set(blob, size);
  return blob;
}

export function thumbnailSource(blob: Blob) {
  const size = dimensions.get(blob);
  return size && typeof createImageBitmap === "function" ? { ...size, blob } : null;
}

type Source = NonNullable<ReturnType<typeof thumbnailSource>>;
const pending = new Set<() => void>();
let active = 0;

function pump() {
  while (active < MAX_ACTIVE && pending.size) {
    const run = pending.values().next().value!;
    pending.delete(run);
    run();
  }
}

// A native read finishing does not imply its PNG has finished decoding. Bound
// these jobs separately and hold the slot until even an abandoned decode ends.
export function paintThumbnail(canvas: HTMLCanvasElement, source: Source, done: (ok: boolean) => void) {
  let cancelled = false;
  async function start() {
    active++;
    let bitmap: ImageBitmap | undefined;
    let painted = false;
    try {
      const context = canvas.getContext("bitmaprenderer");
      if (!context) return;
      bitmap = await createImageBitmap(source.blob, {
        resizeWidth: source.width, resizeHeight: source.height, resizeQuality: "high",
      });
      if (cancelled || bitmap.width !== source.width || bitmap.height !== source.height) return;
      canvas.width = source.width;
      canvas.height = source.height;
      context.transferFromImageBitmap(bitmap);
      bitmap = undefined; // Ownership passed to the canvas.
      painted = true;
    } catch {
      // Unsupported bitmap transfer or decode: fall back to the original img.
    } finally {
      bitmap?.close();
      active--;
      if (pending.size) queueMicrotask(pump);
      if (!cancelled) done(painted);
    }
  }
  if (pending.size >= 4096) done(false);
  else {
    pending.add(start);
    pump();
  }
  return () => {
    cancelled = true;
    pending.delete(start);
    canvas.width = canvas.height = 0;
  };
}
