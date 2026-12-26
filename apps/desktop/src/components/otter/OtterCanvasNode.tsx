import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent, type ReactElement, type RefObject } from "react";

import { useUiText, type UiTextHandle } from "../../i18n/index.ts";
import {
  getOtterCanvasNodePresentation,
  otterCanvasPreviewPath,
  viewportExtent,
  viewportOffset,
  type OtterCanvasLayout,
  type OtterCanvasLayoutNode,
  type OtterCanvasSnapshot,
} from "../../services/otterCanvas.ts";
import { includesNode, type SceneWindow } from "../../services/otterCanvas/sceneWindow.ts";
import { createPreviewStash, type PreviewStash } from "../../services/otterCanvasPreviewStash.ts";
import { fitsThumbnail, nativePreviewBlob, paintThumbnail, thumbnailSource } from "../../services/otterCanvasThumbnail.ts";
import { loadOtterCanvasPreview } from "../../services/loomApi.ts";
import { sameNodeDisplay } from "./otterCanvasRendering.ts";

interface OtterCanvasNodeProps {
  node: OtterCanvasLayoutNode;
  deferPreview: boolean;
  small: boolean;
  stash: PreviewStash;
  translate: UiTextHandle["t"];
  baseUrl: string;
  viewportWidth: number;
  viewportHeight: number;
  world?: OtterCanvasSnapshot["bounds"];
  selected?: boolean;
  interactive: boolean;
  onSelect?: (nodeId: string) => void;
  onClick?: (event: MouseEvent<HTMLButtonElement>) => void;
}

interface NodeLayerProps {
  snapshot: OtterCanvasSnapshot;
  layout: OtterCanvasLayout;
  clip: SceneWindow | null;
  large: boolean;
  surfaceWidth: number;
  surfaceHeight: number;
  selectedNodeId: string | null;
  highlighted: Set<string>;
  baseUrl: string;
  hasNodes: boolean;
  onSelect: (nodeId: string) => void;
}

// One character per preview, in button order. Equal strings let React reuse
// the button list across different windows and scales without retaining a
// projected layout. Hidden images never need a thumbnail size decision.
function previewModes(indices: number[], projected: OtterCanvasLayoutNode[] | null, clip: SceneWindow | null) {
  if (!projected) return "";
  const density = globalThis.devicePixelRatio || 1;
  let modes = "";
  for (const i of indices) {
    const node = projected[i];
    if (clip && !includesNode(clip, node)) modes += "D";
    else modes += fitsThumbnail(node.width, node.height, density) ? "S" : "F";
  }
  return modes;
}

type ButtonIndex = Map<string, number[]>;

function indexButtons(nodes: OtterCanvasSnapshot["nodes"]) {
  const index: ButtonIndex = new Map();
  nodes.forEach(({ id }, i) => {
    const group = index.get(id);
    if (group) group.push(i);
    else index.set(id, [i]);
  });
  return index;
}

// The layer owns aria-pressed on its keyed buttons. A live read can replace
// every node object without changing the keys or remounting any buttons.
function useButtonSelection(nodes: OtterCanvasSnapshot["nodes"], selected: Set<string> | null) {
  const layer = useRef<HTMLDivElement>(null);
  const previous = useRef<{
    nodes: OtterCanvasSnapshot["nodes"];
    index: ButtonIndex;
    selected: Set<string>;
  } | null>(null);
  useLayoutEffect(() => {
    const last = previous.current;
    if (!last && !selected) return;
    const sameKeys = last && (last.nodes === nodes || (last.nodes.length === nodes.length &&
      nodes.every((node, i) => last.nodes[i].id === node.id)));
    const index = sameKeys ? last.index : indexButtons(nodes);
    // NodeButtons emits one direct child per position. Keep only numeric
    // offsets, never DOM references to nodes removed by a later snapshot.
    const buttons = layer.current!.children;
    if (last && last.selected !== selected) {
      for (const id of last.selected) {
        if (selected?.has(id)) continue;
        for (const i of index.get(id) ?? []) buttons[i].setAttribute("aria-pressed", "false");
      }
    }
    if (selected && (!sameKeys || last.selected !== selected)) {
      for (const id of selected) {
        if (sameKeys && last.selected.has(id)) continue;
        for (const i of index.get(id) ?? []) buttons[i].setAttribute("aria-pressed", "true");
      }
    }
    previous.current = selected ? { nodes, index, selected } : null;
  }, [nodes, selected]);
  return layer;
}

export const DENSE_NODE_COUNT = 512;

// The layer owns data-distant. Recheck button order on a live snapshot,
// but touch the DOM only at window crossings during camera movement.
function usePlaceholderWindow(layer: RefObject<HTMLDivElement | null>, positions: OtterCanvasLayoutNode[],
  nodes: OtterCanvasLayoutNode[], clip: SceneWindow | null) {
  const previous = useRef<{ positions: OtterCanvasLayoutNode[]; distant: Uint8Array } | null>(null);
  useLayoutEffect(() => {
    const last = previous.current;
    if (!last && !clip) return;
    const buttons = layer.current!.children;
    const same = last?.positions === positions;
    const distant = last?.distant.length === nodes.length ? last.distant : new Uint8Array(nodes.length);
    // Wake at the window edge, but wait another 160px before sleeping again.
    // A single wheel step back and forth must not re-lay out a row each time.
    const outer = clip && { ...clip, left: clip.left - 160, top: clip.top - 160,
      right: clip.right + 160, bottom: clip.bottom + 160 };
    for (let i = 0; i < nodes.length; i++) {
      const moved = last && !same && last.positions[i]?.id !== positions[i].id;
      const prior = last?.distant[i] ?? 0;
      const region = prior || moved ? clip : outer;
      const hide = region && !nodes[i].previewAvailable && !includesNode(region, nodes[i]) ? 1 : 0;
      if (moved || prior !== hide) buttons[i].toggleAttribute("data-distant", !!hide);
      distant[i] = hide;
    }
    previous.current = clip ? { positions, distant } : null;
  }, [layer, positions, nodes, clip]);
}

// Size the containing block on zoom. Unlike transform:scale, this keeps text,
// minimum sizes and borders in CSS pixels. Avoid degenerate or extreme CSS sizes.
export const OtterCanvasNodeLayer = memo(function OtterCanvasNodeLayer({
  snapshot, layout, clip, large, surfaceWidth, surfaceHeight, selectedNodeId, highlighted, baseUrl, hasNodes, onSelect,
}: NodeLayerProps) {
  // Share one language subscription instead of installing a listener per button.
  const { t } = useUiText();
  const [stash] = useState(createPreviewStash);
  // Invalidate before old passive cleanups can return bytes to a new source.
  useLayoutEffect(() => () => stash.reset(), [stash, snapshot, baseUrl]);
  const layerWidth = snapshot.bounds.width * layout.scale;
  const layerHeight = snapshot.bounds.height * layout.scale;
  const scaled = large && layerWidth >= 64 && layerWidth <= 1_000_000 && layerHeight >= 64 && layerHeight <= 1_000_000;
  // Don't clone every node (including ports and workflow metadata) just to
  // subtract the same origin. Only buttons that render need the conversion.
  const world = scaled ? snapshot.bounds : undefined;
  const positions = world ? snapshot.nodes : layout.nodes;
  const layer = useButtonSelection(positions, selectedNodeId === null ? null : highlighted);
  const previews = useMemo(() => {
    const indices: number[] = [];
    snapshot.nodes.forEach((node, i) => { if (node.previewAvailable) indices.push(i); });
    return indices;
  }, [snapshot]);
  const modes = previewModes(previews, clip || !world ? layout.nodes : null, clip);
  // Avoid charging a sparse close-up for the rest of a large graph. Estimate
  // density from world area without visiting buttons on every zoom or pan.
  const dense = positions.length >= DENSE_NODE_COUNT;
  usePlaceholderWindow(layer, positions, layout.nodes, dense && scaled ? clip : null);
  const overview = dense && scaled && layout.scale < .5 &&
    layerWidth * layerHeight <= 4 * surfaceWidth * surfaceHeight;
  // Small world-space placeholders occupy at most 32px here. Switch the
  // layer, not every keyed button, when crossing the readability threshold.
  const compact = overview && layout.scale <= .25;
  return (
    <div ref={layer} className="otter-canvas-node-layer" data-scaled={scaled || undefined}
      data-dense={dense || undefined} data-overview={overview || undefined}
      data-compact={compact || undefined}
      data-windowed={dense && scaled && clip ? true : undefined}
      data-bulk-selection={(dense && selectedNodeId !== null && highlighted.size >= 256) || undefined}
      style={world ? {
        width: `${(layerWidth / surfaceWidth) * 100}%`,
        height: `${(layerHeight / surfaceHeight) * 100}%`,
      } : undefined}>
      <NodeButtons positions={positions} modes={modes} stash={stash} translate={t} baseUrl={baseUrl}
        world={world} viewportWidth={world?.width ?? surfaceWidth} viewportHeight={world?.height ?? surfaceHeight}
        interactive={hasNodes} onSelect={onSelect} />
    </div>
  );
});

type ButtonContext = Pick<OtterCanvasNodeProps, "stash" | "translate" | "baseUrl" | "viewportWidth" |
  "viewportHeight" | "world" | "interactive" | "onSelect">;

function sameButtonContext(a: ButtonContext, b: ButtonContext) {
  return a.stash === b.stash && a.baseUrl === b.baseUrl && a.translate === b.translate &&
    Object.is(a.world?.x, b.world?.x) && Object.is(a.world?.y, b.world?.y) &&
    Object.is(a.viewportWidth, b.viewportWidth) && Object.is(a.viewportHeight, b.viewportHeight) &&
    a.interactive === b.interactive && a.onSelect === b.onSelect;
}

type NodeButtonsProps = ButtonContext & Pick<NodeLayerProps, "onSelect"> & {
  positions: OtterCanvasLayoutNode[];
  modes: string;
};

type ButtonFrame = { input: NodeButtonsProps; buttons: ReactElement[] };

// Resolve shifted keys only after an insertion, removal or reorder. Keep this
// index local to the refresh; ordinary metadata updates need no map at all.
function buttonSlots({ positions, modes }: NodeButtonsProps) {
  const slots = new Map<string, { index: number; mode?: string }>();
  let preview = 0;
  positions.forEach((node, index) => {
    slots.set(node.id, { index, mode: node.previewAvailable ? modes[preview++] : undefined });
  });
  return slots;
}

// Reuse individual elements without introducing groups that break keyed focus
// on reorder. A metadata-only refresh can reuse the entire array as well.
function buttonFrame(input: NodeButtonsProps, click: NonNullable<OtterCanvasNodeProps["onClick"]>, prior?: ButtonFrame): ButtonFrame {
  const { positions, modes, stash, translate, baseUrl, world, viewportWidth, viewportHeight, interactive } = input;
  let buttons = prior?.buttons ?? new Array<ReactElement>(positions.length);
  if (buttons.length !== positions.length) buttons = buttons.slice(0, positions.length);
  // Most live reads have no per-preview modes. Skip the unchanged prefix
  // without consulting preview availability or resolving keys twice.
  let i = 0;
  if (prior && !modes && !prior.input.modes) {
    const shared = Math.min(positions.length, prior.input.positions.length);
    while (i < shared && sameNodeDisplay(prior.input.positions[i], positions[i])) i++;
  }
  let slots: ReturnType<typeof buttonSlots> | undefined;
  // An earlier node can gain or lose its preview without moving any buttons.
  let preview = 0, oldPreview = 0;
  for (; i < positions.length; i++) {
    const node = positions[i];
    const mode = node.previewAvailable ? modes[preview++] : undefined;
    if (prior) {
      const old = prior.input.positions[i];
      const oldMode = old?.previewAvailable ? prior.input.modes[oldPreview++] : undefined;
      if (old && oldMode === mode && sameNodeDisplay(old, node)) continue;
      if (buttons === prior.buttons) buttons = buttons.slice();
      if (old && old.id !== node.id) slots ??= buttonSlots(prior.input);
      const slot = slots?.get(node.id);
      if (slot && slot.mode === mode && sameNodeDisplay(prior.input.positions[slot.index], node)) {
        buttons[i] = prior.buttons[slot.index];
        continue;
      }
    }
    buttons[i] = nodeButton({ node, stash, translate, baseUrl, world, viewportWidth, viewportHeight, interactive,
      onClick: click, deferPreview: mode === "D", small: mode === "S" }, node.id);
  }
  return { input, buttons };
}

// Bail out above the list: returning an unchanged array alone still walks every key.
const ButtonList = memo(({ buttons }: Pick<ButtonFrame, "buttons">) => buttons);

const NodeButtons = memo(function NodeButtons(input: NodeButtonsProps) {
  const { onSelect } = input;
  // currentTarget stays the button even for clicks on a nested image or error message.
  const click = useCallback((event: MouseEvent<HTMLButtonElement>) => {
    onSelect(event.currentTarget.dataset.nodeId!);
  }, [onSelect]);
  const [frame, setFrame] = useState(() => buttonFrame(input, click));
  // Keep one immutable frame in React state so interrupted renders can't
  // mutate the committed list. Context changes invalidate every element.
  const sameContext = sameButtonContext(frame.input, input);
  if (!sameContext || frame.input.positions !== input.positions || frame.input.modes !== input.modes) {
    const next = buttonFrame(input, click, sameContext ? frame : undefined);
    if (next.buttons !== frame.buttons) setFrame(next);
  }
  return <ButtonList buttons={frame.buttons} />;
});

export const OtterCanvasNode = memo(function OtterCanvasNode(props: OtterCanvasNodeProps) {
  return nodeButton(props);
}, (a, b) => a.deferPreview === b.deferPreview && a.small === b.small &&
  a.selected === b.selected && a.onClick === b.onClick && sameButtonContext(a, b) && sameNodeDisplay(a.node, b.node));

// The layer already memoizes each element. Build keyed host buttons directly
// there, without a second memo component per node. Effects stay in NodePreview.
function nodeButton({
  node,
  deferPreview,
  small,
  stash,
  translate,
  baseUrl,
  world,
  viewportWidth,
  viewportHeight,
  selected,
  interactive,
  onSelect,
  onClick,
}: OtterCanvasNodeProps, key?: string) {
  const previewPath = deferPreview ? null : otterCanvasPreviewPath(node);
  const fallback = getOtterCanvasNodePresentation(node, { hasResolvedPreview: false, previewFailed: false }, translate);
  const plain = !previewPath && fallback.placeholderTone === "neutral";
  const x = world ? viewportOffset(node.x, world.x) : node.x;
  const y = world ? viewportOffset(node.y, world.y) : node.y;
  const width = world ? viewportExtent(node.width) : node.width;
  const height = world ? viewportExtent(node.height) : node.height;
  const smallPlaceholder = plain && !node.previewAvailable && node.status !== "error" &&
    width <= 128 && height <= 128;
  let className = `otter-canvas-node otter-canvas-node--${node.kind}`;
  if (node.status === "error") className += " otter-canvas-node--status-error";
  if (plain) className += " otter-canvas-node--plain";
  if (smallPlaceholder) className += " otter-canvas-node--small-placeholder";

  return (
    <button
      key={key}
      className={className}
      data-testid="otter-canvas-node"
      data-node-id={node.id}
      type="button"
      disabled={!interactive}
      aria-label={node.label}
      title={smallPlaceholder ? fallback.placeholderText ?? undefined : undefined}
      // Layer-managed buttons always mount unpressed; the layout effect owns subsequent changes.
      aria-pressed={selected ?? false}
      onClick={onClick ?? (() => onSelect?.(node.id))}
      style={{
        left: `${(x / viewportWidth) * 100}%`,
        top: `${(y / viewportHeight) * 100}%`,
        width: `${(width / viewportWidth) * 100}%`,
        height: `${(height / viewportHeight) * 100}%`,
      }}
    >
      {previewPath ? (
        <NodePreview key={JSON.stringify([baseUrl, previewPath])} node={node} baseUrl={baseUrl}
          path={previewPath} small={small} stash={stash} placeholder={fallback.placeholderText} />
      ) : plain ? fallback.placeholderText : (
        <span className="otter-canvas-node__placeholder otter-canvas-node__placeholder--error">
          <span className="otter-canvas-node__placeholder-title">{fallback.placeholderText}</span>
          {fallback.detailText ? (
            <span className="otter-canvas-node__placeholder-detail">{fallback.detailText}</span>
          ) : null}
        </span>
      )}
    </button>
  );
}

// Only eligible, nearby images own an effect. The key includes the daemon and
// path so a new source starts empty without replacing its focusable button.
function NodePreview({ node, baseUrl, path, stash, small, placeholder }: {
  node: OtterCanvasLayoutNode;
  small: boolean;
  stash: PreviewStash;
  baseUrl: string;
  path: string;
  placeholder: string | null;
}) {
  const [source, setSource] = useState<{
    src?: string;
    attach?: (img: HTMLImageElement | null) => (() => void) | undefined;
    thumb: ReturnType<typeof thumbnailSource>;
  } | null>(null);
  const native = useRef<{ blob: Blob; loaded: boolean } | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    const slot = stash.acquire(path);
    const release = slot?.release;
    const request = slot?.blob ? Promise.resolve(slot.blob) : loadOtterCanvasPreview(baseUrl, path, controller.signal);
    void request
      .then(preview => {
        if (controller.signal.aborted) return;
        if (typeof preview === "string") {
          setSource({ src: preview, thumb: null });
        } else {
          const blob = preview instanceof Blob ? preview : nativePreviewBlob(preview);
          native.current = { blob, loaded: false };
          setSource({
            thumb: thumbnailSource(blob),
            // Only a mounted full-size img owns a URL. A zoom back to the
            // thumbnail releases it without dropping the encoded source.
            attach(img) {
              if (!img) return;
              const url = URL.createObjectURL(blob);
              img.src = url;
              return () => URL.revokeObjectURL(url);
            },
          });
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) setSource(null);
      });
    return () => {
      controller.abort();
      const image = native.current;
      native.current = null;
      if (image?.loaded) release?.(image.blob);
    };
  }, [baseUrl, path, stash]);

  // Minified stickers show a 1:1 crop of the saved image, not a scaled thumbnail.
  const crop = node.minified && node.crop && node.crop.imageWidthRatio > 0 && node.crop.imageHeightRatio > 0
    ? node.crop : null;
  const canvas = useRef<HTMLCanvasElement>(null);
  const [display, setDisplay] = useState<"pending" | "thumbnail" | "original" | "fallback">("pending");
  const reduce = !!source?.thumb && small && !crop && display !== "fallback";
  // Keep the current raster while the replacement loads across a zoom boundary.
  const thumb = reduce || display === "thumbnail" ? source?.thumb : null;
  useEffect(() => {
    if (!thumb || !canvas.current) return;
    return paintThumbnail(canvas.current, thumb, ok => {
      if (ok && native.current) native.current.loaded = true;
      setDisplay(ok ? "thumbnail" : "fallback");
    });
  }, [thumb]);

  if (!source) return <span className="otter-canvas-node__placeholder">{placeholder}</span>;
  return <>
    {thumb && <canvas width={0} height={0} ref={canvas} aria-hidden="true" style={{ opacity: node.opacity }} />}
    {(!reduce || display === "original") && <img
      className={crop ? "otter-canvas-node__crop" : undefined}
      ref={source.attach}
      src={source.src}
      alt=""
      aria-hidden="true"
      draggable={false}
      onLoad={() => {
        if (native.current) native.current.loaded = true;
        if (source.thumb && display !== "fallback") setDisplay("original");
      }}
      onError={() => {
        native.current = null;
        setSource(null);
      }}
      style={crop ? {
        position: "absolute",
        left: `${-crop.offsetXRatio * 100}%`,
        top: `${-crop.offsetYRatio * 100}%`,
        width: `${crop.imageWidthRatio * 100}%`,
        height: `${crop.imageHeightRatio * 100}%`,
        maxWidth: "none",
        maxHeight: "none",
        objectFit: "fill",
        display: "block",
        opacity: node.opacity,
      } : { opacity: node.opacity }}
    />}
  </>;
}
