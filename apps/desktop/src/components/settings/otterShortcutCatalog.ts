// Deduplicated Otter shortcut catalog across capture, sticker, annotate, edit, and Art.
import { uiText } from "../../i18n/index.ts";
import { type Action, type Chord } from "../../services/loomApi/shortcutPolicy.ts";
import { ALL_OTTER_SHORTCUT_CONTEXTS, type OtterShortcutContext, type OtterShortcutDisplayItem, type OtterShortcutGestureAction } from "./settingsModel";

export type OtterShortcutCategoryId = "all" | "capture" | "sticker" | "annotate" | "edit" | "art";

export interface OtterCatalogShortcutItem extends OtterShortcutDisplayItem {
  category: Exclude<OtterShortcutCategoryId, "all">;
  policyAction?: Action;
}

function createCatalogItem(
  id: string,
  category: Exclude<OtterShortcutCategoryId, "all">,
  labelKey: string,
  keys: string[],
  contexts: OtterShortcutContext[],
  options: {
    sourceId?: string;
    policyAction?: Action;
    gestureAction?: OtterShortcutGestureAction;
    conflictFamily?: string;
  } = {},
): OtterCatalogShortcutItem {
  return {
    id,
    category,
    keys,
    contexts,
    ...options,
    get label() {
      return uiText(labelKey);
    },
    get description() {
      return uiText(labelKey);
    },
  };
}

export const OTTER_SHORTCUT_CATEGORIES: readonly { id: OtterShortcutCategoryId; labelKey: string; sectionTitleKey?: string }[] = [
  { id: "all", labelKey: "settings.shortcuts.cat.all" },
  { id: "capture", labelKey: "settings.shortcuts.cat.capture", sectionTitleKey: "settings.shortcuts.section.capture" },
  { id: "sticker", labelKey: "settings.shortcuts.cat.sticker", sectionTitleKey: "settings.shortcuts.section.sticker" },
  { id: "annotate", labelKey: "settings.shortcuts.cat.annotate", sectionTitleKey: "settings.shortcuts.section.annotate" },
  { id: "edit", labelKey: "settings.shortcuts.cat.edit", sectionTitleKey: "settings.shortcuts.section.edit" },
  { id: "art", labelKey: "settings.shortcuts.cat.art", sectionTitleKey: "settings.shortcuts.section.art" },
];

export const OTTER_UNIFIED_SHORTCUTS: readonly OtterCatalogShortcutItem[] = [
  // 1. Global Capture
  createCatalogItem("capture", "capture", "settings.builtin.capture.region", ["Ctrl+1"], ALL_OTTER_SHORTCUT_CONTEXTS, { sourceId: "capture", policyAction: "capture.region" }),
  createCatalogItem("freeze-capture", "capture", "settings.builtin.capture.freeze", ["Ctrl+Shift+1"], ALL_OTTER_SHORTCUT_CONTEXTS, { sourceId: "freeze_capture", policyAction: "capture.freeze" }),
  createCatalogItem("live-capture", "capture", "settings.shortcuts.short.liveCapture", ["Ctrl+2"], ALL_OTTER_SHORTCUT_CONTEXTS, { sourceId: "live_capture", policyAction: "capture.live" }),
  createCatalogItem("long-capture", "capture", "settings.shortcuts.item.long-capture.label", ["Ctrl+3"], ALL_OTTER_SHORTCUT_CONTEXTS, { sourceId: "long_capture", policyAction: "capture.scroll" }),
  createCatalogItem("delay-capture", "capture", "settings.shortcuts.short.delayCapture", [], ALL_OTTER_SHORTCUT_CONTEXTS, { sourceId: "delay_capture", policyAction: "capture.delay" }),
  createCatalogItem("open-image", "capture", "settings.shortcuts.item.open-image.label", ["Ctrl+O"], ALL_OTTER_SHORTCUT_CONTEXTS, { sourceId: "open_image" }),
  createCatalogItem("toggle-clean-view", "capture", "settings.shortcuts.item.toggle-clean-view.label", ["Ctrl+Shift+4"], ALL_OTTER_SHORTCUT_CONTEXTS, { sourceId: "toggle_clean_view" }),
  createCatalogItem("restore-input", "capture", "settings.shortcuts.short.exitPassthrough", [], ALL_OTTER_SHORTCUT_CONTEXTS, { sourceId: "pin_restore_input", policyAction: "pin.restore-input" }),
  createCatalogItem("toggle-hotkeys", "capture", "settings.shortcuts.short.pauseHotkeys", [], ALL_OTTER_SHORTCUT_CONTEXTS, { sourceId: "shortcuts_toggle", policyAction: "shortcuts.toggle" }),
  createCatalogItem("force-close", "capture", "settings.shortcuts.item.force-close.label", ["Esc × 3"], ALL_OTTER_SHORTCUT_CONTEXTS),

  // 2. Sticker Operations (9)
  createCatalogItem("save", "sticker", "settings.shortcuts.item.save.label", ["Ctrl+S"], ["unit-selected"], { sourceId: "save_image" }),
  createCatalogItem("copy", "sticker", "settings.shortcuts.short.copy", ["Ctrl+C"], ["unit-selected", "sticker-editing"], { sourceId: "copy_unit" }),
  createCatalogItem("paste", "sticker", "settings.shortcuts.short.paste", ["Ctrl+V"], ["unit-selected", "canvas", "sticker-editing"], { sourceId: "paste_unit" }),
  createCatalogItem("cancel-delete", "sticker", "settings.shortcuts.short.cancelOrDelete", ["Escape", "Delete", "Backspace"], ["capture-selecting", "sticker-editing", "unit-selected"], {
    sourceId: "delete_unit",
    conflictFamily: "contextual-cancel-delete",
  }),
  createCatalogItem("sticker-resize", "sticker", "settings.shortcuts.item.sticker-resize.label", ["Ctrl+Wheel"], ["unit-selected"], { sourceId: "sticker_resize", gestureAction: "wheel" }),
  createCatalogItem("sticker-opacity", "sticker", "settings.shortcuts.short.opacity", ["Alt+Wheel"], ["unit-selected"], { sourceId: "sticker_opacity", gestureAction: "wheel" }),
  createCatalogItem("drag-align", "sticker", "settings.shortcuts.item.drag-align.label", ["Alt+Drag"], ["unit-selected"], { sourceId: "drag_alignment", gestureAction: "drag" }),
  createCatalogItem("drag-out", "sticker", "settings.shortcuts.item.drag-out.label", ["Shift+Drag"], ["unit-selected"], { sourceId: "drag_out", gestureAction: "drag" }),
  createCatalogItem("drag-cascade", "sticker", "settings.shortcuts.item.drag-cascade.label", ["Ctrl+Drag"], ["unit-selected"], { sourceId: "drag_cascade", gestureAction: "drag" }),

  // 3. Capture Annotation Tools (19)
  createCatalogItem("tool-select", "annotate", "settings.builtin.tool.select", ["S"], ["capture-selecting"], { sourceId: "tool_select", policyAction: "tool.select" }),
  createCatalogItem("tool-pan", "annotate", "settings.builtin.tool.pan", ["V"], ["capture-selecting"], { sourceId: "tool_pan", policyAction: "tool.pan" }),
  createCatalogItem("tool-brush", "annotate", "settings.builtin.tool.brush", ["B"], ["capture-selecting"], { sourceId: "tool_brush", policyAction: "tool.brush" }),
  createCatalogItem("tool-paintbrush", "annotate", "settings.builtin.tool.paintbrush", ["J"], ["capture-selecting"], { sourceId: "tool_paintbrush", policyAction: "tool.paintbrush" }),
  createCatalogItem("tool-line", "annotate", "settings.builtin.tool.line", ["L"], ["capture-selecting"], { sourceId: "tool_line", policyAction: "tool.line" }),
  createCatalogItem("tool-bezier", "annotate", "settings.shortcuts.short.curve", ["K"], ["capture-selecting"], { sourceId: "tool_bezier", policyAction: "tool.bezier" }),
  createCatalogItem("tool-rectangle", "annotate", "settings.builtin.tool.rectangle", ["R"], ["capture-selecting"], { sourceId: "tool_rectangle", policyAction: "tool.rectangle" }),
  createCatalogItem("tool-ellipse", "annotate", "settings.builtin.tool.ellipse", ["E"], ["capture-selecting"], { sourceId: "tool_ellipse", policyAction: "tool.ellipse" }),
  createCatalogItem("tool-triangle", "annotate", "settings.builtin.tool.triangle", ["T"], ["capture-selecting"], { sourceId: "tool_triangle", policyAction: "tool.triangle" }),
  createCatalogItem("tool-polygon", "annotate", "settings.builtin.tool.polygon", ["P"], ["capture-selecting"], { sourceId: "tool_polygon", policyAction: "tool.polygon" }),
  createCatalogItem("tool-text", "annotate", "settings.builtin.tool.text", ["X"], ["capture-selecting"], { sourceId: "tool_text", policyAction: "tool.text" }),
  createCatalogItem("tool-serial", "annotate", "settings.builtin.tool.serial", ["N"], ["capture-selecting"], { sourceId: "tool_serial", policyAction: "tool.serial" }),
  createCatalogItem("tool-mosaic", "annotate", "settings.builtin.tool.mosaic", ["M"], ["capture-selecting"], { sourceId: "tool_mosaic", policyAction: "tool.mosaic" }),
  createCatalogItem("tool-blur", "annotate", "settings.builtin.tool.blur", ["G"], ["capture-selecting"], { sourceId: "tool_blur", policyAction: "tool.blur" }),
  createCatalogItem("tool-eraser", "annotate", "settings.builtin.tool.eraser", ["W"], ["capture-selecting"], { sourceId: "tool_eraser", policyAction: "tool.eraser" }),
  createCatalogItem("tool-magnifier", "annotate", "settings.shortcuts.short.magnifier", [], ["capture-selecting"], { sourceId: "tool_magnifier", policyAction: "tool.magnifier" }),
  createCatalogItem("tool-spot-rect", "annotate", "settings.shortcuts.short.spotRect", [], ["capture-selecting"], { sourceId: "tool_spot_rect", policyAction: "tool.spot.rect" }),
  createCatalogItem("tool-spot-round", "annotate", "settings.shortcuts.short.spotRound", [], ["capture-selecting"], { sourceId: "tool_spot_round", policyAction: "tool.spot.round" }),
  createCatalogItem("tool-spot-ellipse", "annotate", "settings.shortcuts.short.spotEllipse", [], ["capture-selecting"], { sourceId: "tool_spot_ellipse", policyAction: "tool.spot.ellipse" }),

  // 4. Sticker Edit & Transform (12)
  createCatalogItem("toggle-sticker-toolbar", "edit", "settings.shortcuts.item.toggle-sticker-toolbar.label", ["Ctrl+E"], ALL_OTTER_SHORTCUT_CONTEXTS, { sourceId: "toggle_sticker_toolbar" }),
  createCatalogItem("undo-edit", "edit", "settings.shortcuts.short.undo", ["Ctrl+Z"], ["sticker-editing"], { sourceId: "undo_edit" }),
  createCatalogItem("redo-edit", "edit", "settings.shortcuts.short.redo", ["Ctrl+Y"], ["sticker-editing"], { sourceId: "redo_edit" }),
  createCatalogItem("transform-select", "edit", "settings.shortcuts.item.transform-select.label", ["Q"], ["unit-selected", "sticker-editing"], { sourceId: "transform_select" }),
  createCatalogItem("transform-move", "edit", "settings.shortcuts.item.transform-move.label", ["W"], ["unit-selected", "sticker-editing"], { sourceId: "transform_move" }),
  createCatalogItem("transform-rotate", "edit", "settings.shortcuts.item.transform-rotate.label", ["E"], ["unit-selected", "sticker-editing"], { sourceId: "transform_rotate" }),
  createCatalogItem("transform-scale", "edit", "settings.shortcuts.item.transform-scale.label", ["R"], ["unit-selected", "sticker-editing"], { sourceId: "transform_scale" }),
  createCatalogItem("control-multi-select", "edit", "settings.shortcuts.item.control-multi-select.label", ["Shift+Click"], ["sticker-editing"], { sourceId: "control_multi_select", gestureAction: "click" }),
  createCatalogItem("control-quick-move", "edit", "settings.shortcuts.short.quickMove", ["Alt+Drag"], ["sticker-editing"], { sourceId: "control_quick_move", gestureAction: "drag" }),
  createCatalogItem("control-quick-rotate", "edit", "settings.shortcuts.short.quickRotate", ["Ctrl+Drag"], ["sticker-editing"], { sourceId: "control_quick_rotate", gestureAction: "drag" }),
  createCatalogItem("control-scale", "edit", "settings.shortcuts.short.centerScale", ["Ctrl+Alt+Wheel"], ["sticker-editing"], { sourceId: "control_scale", gestureAction: "wheel" }),
  createCatalogItem("control-scale-own-center", "edit", "settings.shortcuts.short.ownScale", ["Ctrl+Alt+Shift+Wheel"], ["sticker-editing"], { sourceId: "control_scale_own_center", gestureAction: "wheel" }),

  // 5. Art Panels (2 + custom bindings)
  createCatalogItem("toggle-actions", "art", "settings.shortcuts.item.toggle-actions.label", ["Shift+1"], ["unit-selected"], { sourceId: "toggle_actions" }),
  createCatalogItem("toggle-params", "art", "settings.shortcuts.item.toggle-params.label", ["Tab"], ["unit-selected"], { sourceId: "toggle_params" }),
];

export function parseChordFromKeyString(raw: string): Chord | null {
  const first = raw.split("/")[0]?.trim() ?? "";
  if (!first) return null;
  const parts = first.split("+").map((part) => part.trim()).filter(Boolean);
  if (parts.length === 0) return null;
  let modifiers = 0;
  let keyToken = "";
  for (const part of parts) {
    const upper = part.toUpperCase();
    if (upper === "ALT") modifiers |= 1;
    else if (upper === "CTRL" || upper === "CONTROL") modifiers |= 2;
    else if (upper === "SHIFT") modifiers |= 4;
    else if (upper === "META") return null;
    else keyToken = upper;
  }
  if (!keyToken) return null;
  if (/^F([1-9]|1[01])$/.test(keyToken)) {
    return { key: 111 + Number(keyToken.slice(1)), modifiers };
  }
  if (/^[A-Z0-9]$/.test(keyToken)) {
    return { key: keyToken.charCodeAt(0), modifiers };
  }
  return null;
}
