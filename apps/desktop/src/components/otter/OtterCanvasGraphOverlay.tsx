// Renders Otter-style directional node ports and glowing Bezier link wires above canvas nodes.

import { memo, useLayoutEffect, useRef, useState } from "react";

import { wirePath, type OverlayWire } from "../../services/otterCanvas/edgeGeometry.ts";
import { sameOverlay, type OverlayInput } from "../../services/otterCanvas/overlayInputs.ts";
import { projectOverlayFrame } from "../../services/otterCanvas/ports.ts";
import { includesPort, includesWire, OVERLAY_OVERVIEW_SCALE, type SceneWindow } from "../../services/otterCanvas/sceneWindow.ts";
import { OtterCanvasPortMarkers, portRuns } from "./OtterCanvasPortMarkers";
import { OtterCanvasPortLayer } from "./OtterCanvasPortLayer";
import { batchPaths } from "./otterCanvasPathData";

interface OtterCanvasGraphOverlayProps extends OverlayInput {
  surfaceWidth: number;
  surfaceHeight: number;
  clip: SceneWindow | null;
  overviewClip?: SceneWindow | null;
}

const OVERVIEW_FILTER_BUDGET = 1024;
const OVERVIEW_FLOW_BUDGET = 256;

// In a dense overview every active link would add two paths and an independent
// animation. Count mounted links, not component size: a close-up keeps its cues.
function wireMode(overview: boolean, wires: OverlayWire[], hasSelection: boolean) {
  if (!overview) return "detail";
  if (hasSelection && wires.length >= OVERVIEW_FLOW_BUDGET) {
    let active = 0;
    for (const wire of wires) if (wire.active && ++active >= OVERVIEW_FLOW_BUDGET) return "static";
  }
  return "selected";
}

export const OtterCanvasGraphOverlay = memo(function OtterCanvasGraphOverlay(props: OtterCanvasGraphOverlayProps) {
  const { surfaceWidth, surfaceHeight, clip: detailClip, overviewClip } = props;
  const clip = overviewClip ?? detailClip;
  // Derive before rendering children. Keep one immutable frame in React state, so
  // an interrupted render cannot mutate the last committed graph or its bindings.
  const [frame, setFrame] = useState(() => projectOverlayFrame(props, undefined, clip));
  const { input, ports, wires } = frame;
  if (frame.clip !== clip || input.layout !== props.layout || input.edges !== props.edges ||
      input.selectedNodeId !== props.selectedNodeId || input.highlighted !== props.highlighted) {
    setFrame(projectOverlayFrame(props, frame, clip));
    return null;
  }

  let visibleWires = clip ? wires.filter(wire => includesWire(clip, wire)) : wires;
  let visiblePorts = clip ? ports.filter(port => includesPort(clip, port)) : ports;
  // Count the wide region first: using the tighter zoom bounds to choose
  // the mode would turn blurs back on for dense overviews. Both windows
  // include paint bleed, so detail can safely use their intersection.
  const large = frame.wireCount + frame.plan.slots.length >= OVERVIEW_FILTER_BUDGET;
  const overview = input.layout.scale < OVERLAY_OVERVIEW_SCALE &&
    visibleWires.length + visiblePorts.length >= OVERVIEW_FILTER_BUDGET;
  if (!overview && overviewClip && detailClip) {
    visibleWires = visibleWires.filter(wire => includesWire(detailClip, wire));
    visiblePorts = visiblePorts.filter(port => includesPort(detailClip, port));
  }
  const batches = overview && portRuns(visiblePorts);
  return (
    <svg
      className="otter-canvas-edges"
      data-large-graph={large || undefined}
      data-overview={overview || undefined}
      viewBox={`0 0 ${surfaceWidth} ${surfaceHeight}`}
      role="presentation"
    >
      <defs>
        <marker
          id="otter-canvas-arrow"
          markerWidth="9"
          markerHeight="7"
          refX="7.8"
          refY="3.5"
          orient="auto"
        >
          <polygon points="0 0.4, 9 3.5, 0 6.6" className="otter-canvas-arrow" />
        </marker>
        <marker
          id="otter-canvas-arrow-active"
          markerWidth="9"
          markerHeight="7"
          refX="7.8"
          refY="3.5"
          orient="auto"
        >
          <polygon points="0 0.4, 9 3.5, 0 6.6" className="otter-canvas-arrow--active" />
        </marker>
      </defs>

      <WireLayer wires={visibleWires} mode={wireMode(overview, visibleWires, input.selectedNodeId !== null)} />
      {batches ? <OtterCanvasPortMarkers runs={batches} /> :
        <OtterCanvasPortLayer ports={visiblePorts} overview={overview} large={large} scale={input.layout.scale} clip={clip} />}
    </svg>
  );
}, (a, b) => a.clip === b.clip && a.overviewClip === b.overviewClip &&
  a.surfaceWidth === b.surfaceWidth && a.surfaceHeight === b.surfaceHeight && sameOverlay(a, b));

interface WireLayerProps { wires: OverlayWire[]; mode: ReturnType<typeof wireMode> }

function detailed(mode: WireLayerProps["mode"], wire: OverlayWire) {
  return mode === "detail" || (mode === "selected" && wire.active);
}

// Bound the cost of a local edit. Never batch across a color change or a
// decorated wire: those links must retain their own paint order and motion.
const WIRE_BATCH = 32;

interface WireRun { start: number; end: number; first: OverlayWire; detailed: boolean }

function wireRuns(wires: OverlayWire[], mode: WireLayerProps["mode"]) {
  const runs: WireRun[] = [];
  for (let start = 0; start < wires.length;) {
    const wire = wires[start];
    const decorate = detailed(mode, wire);
    let end = start + 1;
    if (!decorate) {
      const limit = Math.min(wires.length, start + WIRE_BATCH - start % WIRE_BATCH);
      while (end < limit && wires[end].active === wire.active) end++;
    }
    runs.push({ start, end, first: wire, detailed: decorate });
    start = end;
  }
  return runs;
}

function sameRun(a: WireRun, b: WireRun) {
  return a.first.id === b.first.id && a.first.active === b.first.active && a.detailed === b.detailed &&
    a.start === b.start && a.end === b.end;
}

function strokeWidth(active: boolean) {
  return active ? 3.1 : 2.35;
}

interface WireFrame { runs: WireRun[]; wires: OverlayWire[] }

function geometryChange(last: WireFrame | null, index: number, run: WireRun, wires: OverlayWire[]) {
  const old = last?.runs[index];
  if (!last || !old || !sameRun(old, run)) return "all";
  let sourceMoved = false;
  for (let i = run.start; i < run.end; i++) {
    const a = last.wires[i], b = wires[i];
    if (a === b) continue;
    if (a.target.x !== b.target.x || a.target.y !== b.target.y) return "all";
    if (a.source.x !== b.source.x || a.source.y !== b.source.y) sourceMoved = true;
  }
  return sourceMoved ? "curves" : "none";
}

function WireLayer({ wires, mode }: WireLayerProps) {
  const layer = useRef<SVGGElement>(null);
  const previous = useRef<WireFrame | null>(null);
  const runs = wireRuns(wires, mode);
  // Match by the first wire's offset, not DOM index. A selection can split or
  // merge earlier batches while leaving all later keyed groups intact. Both
  // run lists are ordered, so a single forward scan suffices.
  useLayoutEffect(() => {
    const last = previous.current;
    let prior = 0;
    let group = layer.current!.firstElementChild;
    for (let i = 0; group && i < runs.length; i++, group = group.nextElementSibling) {
      const run = runs[i];
      while (last && prior < last.runs.length && last.runs[prior].start < run.start) prior++;
      const change = geometryChange(last, prior, run, wires);
      if (change === "none") continue;
      if (run.end > run.start + 1) {
        const width = change === "all" ? strokeWidth(run.first.active) : null;
        const { curves, arrows } = batchPaths(wires, run, width);
        group.firstElementChild!.setAttribute("d", curves);
        if (width !== null) group.lastElementChild!.setAttribute("d", arrows);
      } else {
        const d = wirePath(run.first);
        for (let path = group.firstElementChild; path; path = path.nextElementSibling) path.setAttribute("d", d);
      }
    }
    previous.current = { runs, wires };
  }, [runs, wires]);
  return <g ref={layer}><RunGroups runs={runs} /></g>;
}

const RunGroups = memo(function RunGroups({ runs }: { runs: WireRun[] }) {
  return runs.map(({ first, detailed, start, end }) =>
    <Wire key={first.id} active={first.active} detailed={detailed} batch={end > start + 1} />);
}, (a, b) => a.runs.length === b.runs.length && a.runs.every((run, i) => sameRun(run, b.runs[i])));

const Wire = memo(function Wire({ active, detailed, batch }: { active: boolean; detailed: boolean; batch: boolean }) {
  return (
    <g className="otter-canvas-wire-group" data-active={active || undefined} strokeWidth={strokeWidth(active)}>
      {detailed && <path
        className={active ? "otter-canvas-edge-halo otter-canvas-edge-halo--active" : "otter-canvas-edge-halo"}
        fill="none"
      />}
      <path
        className={active ? "otter-canvas-edge--active" : "otter-canvas-edge"}
        fill="none"
        markerEnd={batch ? undefined : active ? "url(#otter-canvas-arrow-active)" : "url(#otter-canvas-arrow)"}
      />
      {batch && <path className={active ? "otter-canvas-arrow--active" : "otter-canvas-arrow"} />}
      {detailed && <path
        className={active ? "otter-canvas-edge-flow otter-canvas-edge-flow--active" : "otter-canvas-edge-flow"}
        fill="none"
      />}
    </g>
  );
});
