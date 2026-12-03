// Runs in the visible fixture WebView, with its real stylesheet and selection handler.
async function checkWire(reduced) {
  const graph = document.querySelector('[data-testid="otter-canvas-thumbnail"]');
  const node = graph?.querySelector('[data-node-id="capture"]');
  const flow = graph?.querySelector(".otter-canvas-edge-flow");
  const arrow = flow?.parentElement.querySelector("path[marker-end]");
  const check = (ok, message) => { if (!ok) throw Error(message); };
  check(!document.hidden && node && flow && arrow, "Missing visible canvas motion fixture");
  check(matchMedia("(prefers-reduced-motion: reduce)").matches === reduced, "Media emulation failed");
  const animations = () => flow.getAnimations().filter(a => a.playState !== "finished");
  const selection = active => {
    check(node.getAttribute("aria-pressed") === String(active), "Node selection changed unexpectedly");
    check(flow.classList.contains("otter-canvas-edge-flow--active") === active, "Lost wire highlight");
    const marker = active ? "otter-canvas-arrow-active" : "otter-canvas-arrow";
    check(arrow.getAttribute("marker-end") === `url(#${marker})` && graph.querySelector(`#${marker} polygon`),
      "Wire lost its direction marker");
  };
  const toggle = async () => { node.click(); await new Promise(requestAnimationFrame); };
  selection(false);
  check(animations().length === 0, "Unselected wire is continuously redrawing");
  try {
    await toggle();
    selection(true);
    if (!reduced) {
      const [cue] = animations();
      check(cue?.playState === "running" && cue.effect.getTiming().iterations === 1,
        "Expected a single, finite selection cue");
      await cue.finished;
      selection(true);
    }
    check(animations().length === 0, "Selected wire did not settle or ignored reduced motion");
  } finally {
    if (node.getAttribute("aria-pressed") === "true") await toggle();
  }
  selection(false);
  check(animations().length === 0, "Deselecting restarted wire animation");
}

export async function verifyWireMotion(client) {
  try {
    for (const value of ["no-preference", "reduce"]) {
      await client.command("Emulation.setEmulatedMedia", {
        features: [{ name: "prefers-reduced-motion", value }],
      });
      await client.evaluate(`(${checkWire})(${value === "reduce"})`, 8000);
    }
  } finally {
    await client.command("Emulation.setEmulatedMedia", { features: [] });
  }
}
