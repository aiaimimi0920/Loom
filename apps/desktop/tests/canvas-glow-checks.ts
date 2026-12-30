// Compare painted shadows, not just the presence of a marker URL. Render the
// production path twice at its original scale, with and without the cache.
async function pixels(badge: SVGPathElement, marker?: SVGMarkerElement) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const box = badge.getBBox();
  svg.setAttribute("width", "64");
  svg.setAttribute("height", "64");
  svg.setAttribute("viewBox", `${box.x + box.width / 2 - 32} ${box.y + box.height / 2 - 32} 64 64`);
  if (marker) svg.appendChild(marker.cloneNode(true));
  const path = badge.cloneNode(false) as SVGPathElement;
  const css = getComputedStyle(badge);
  for (const key of ["stroke", "stroke-width", "stroke-linejoin", "fill", "filter", "paint-order"]) {
    path.style.setProperty(key, css.getPropertyValue(key));
  }
  svg.appendChild(path);
  const image = new Image();
  image.src = `data:image/svg+xml,${encodeURIComponent(new XMLSerializer().serializeToString(svg))}`;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  const context = canvas.getContext("2d")!;
  context.drawImage(image, 0, 0);
  return context.getImageData(0, 0, 64, 64).data;
}

function transitions(group: Element, properties: string[]) {
  const animations = group.getAnimations().filter(a => a instanceof CSSTransition);
  for (const property of properties) {
    if (!animations.some(a => a.transitionProperty === property)) throw Error(`Missing ${property} transition`);
  }
  return animations;
}

// Seek through the real CSS transitions synchronously, independent of frame rate.
export function checkSelectionPaint(svg: Element, badge: Element, clear: () => void) {
  const wire = svg.querySelector(".otter-canvas-edge--active")!;
  const port = badge.parentElement!, group = wire.parentElement!;
  const socket = port.querySelector("circle")!;
  const animate = matchMedia("(prefers-reduced-motion: no-preference) and (forced-colors: none)").matches;
  if (animate) transitions(port, ["fill", "stroke"]).forEach(a => a.finish());
  const accent = getComputedStyle(wire).stroke;
  if (getComputedStyle(wire).strokeWidth !== "3.1px" || getComputedStyle(socket).stroke !== "none" ||
      (animate && getComputedStyle(badge).fill !== accent)) {
    throw Error("Selected wire, badge or socket paint changed");
  }
  clear();
  if (getComputedStyle(wire).transitionDuration !== "0s" || getComputedStyle(badge).transitionDuration !== "0s") {
    throw Error("Large graph zoom paths regained per-element transitions");
  }
  if (!animate) return;
  const leaving = [...transitions(group, ["stroke", "stroke-width"]), ...transitions(port, ["fill", "stroke"])];
  leaving.forEach(a => { a.currentTime = 70; });
  const width = parseFloat(getComputedStyle(wire).strokeWidth), fill = getComputedStyle(badge).fill;
  leaving.forEach(a => a.finish());
  const cyan = "rgb(34, 211, 238)";
  if (!(width > 2.35 && width < 3.1) || fill === accent || fill === cyan ||
      getComputedStyle(wire).strokeWidth !== "2.35px" || getComputedStyle(wire).stroke !== cyan ||
      getComputedStyle(badge).fill !== cyan || getComputedStyle(socket).stroke !== "none") {
    throw Error("Deselection lost interpolated or final paint");
  }
}

export async function checkPortGlows(svg: Element) {
  const badges = svg.querySelectorAll(".otter-canvas-port__badge[marker-start]");
  if (badges.length !== 464 || svg.querySelectorAll("marker image").length !== 2) {
    throw Error(`Expected two shared glows for 464 connected ports, got ${badges.length}`);
  }
  for (const side of ["input", "output"]) {
    const badge = svg.querySelector<SVGPathElement>(`.otter-canvas-port--${side} .otter-canvas-port__badge`)!;
    const id = badge.getAttribute("marker-start")!.slice(5, -1);
    const marker = document.getElementById(id);
    const css = getComputedStyle(badge);
    if (!(marker instanceof SVGMarkerElement) || !svg.contains(marker) || css.filter !== "none" ||
        css.markerStart === "none" || !css.paintOrder.startsWith("markers")) {
      throw Error(`Invalid shared glow for ${side}: ${id}`);
    }
    const actual = await pixels(badge, marker);
    const original = badge.cloneNode(false) as SVGPathElement;
    original.removeAttribute("marker-start");
    badge.parentElement!.appendChild(original);
    let expected;
    try {
      if (getComputedStyle(original).filter === "none") throw Error("Missing CSS shadow reference");
      expected = await pixels(original);
    } finally { original.remove(); }
    // Compare premultiplied color, not near-transparent RGB rounding noise.
    let sum = 0, error = 0, peak = 0, colorPeak = 0;
    for (let i = 3; i < expected.length; i += 4) {
      for (let j = i - 3; j < i; j++) {
        const delta = Math.abs(actual[j] * actual[i] - expected[j] * expected[i]) / 255;
        colorPeak = Math.max(colorPeak, delta);
      }
      if (expected[i] > 128) continue;
      sum += expected[i];
      const delta = Math.abs(actual[i] - expected[i]);
      error += delta;
      peak = Math.max(peak, delta);
    }
    if (sum < 8000 || error > sum * .1 || peak > 6 || colorPeak > 6) {
      throw Error(`Incorrect ${side} glow: reference ${sum}, error ${error}, peaks ${peak}/${colorPeak}`);
    }
  }
}
