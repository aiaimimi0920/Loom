// Wire values are independent of the local Hook/Art action catalog and keyboard layout.
export const defaultKeys = {
  "capture.region": "1", "capture.live": "2", "capture.scroll": "3",
  "capture.delay": "", "pin.restore-input": "", "shortcuts.toggle": "",
  "capture.freeze": "1",
  "tool.pan": "V", "tool.select": "S", "tool.brush": "B", "tool.line": "L",
  "tool.bezier": "K", "tool.paintbrush": "J", "tool.text": "X", "tool.serial": "N",
  "tool.mosaic": "M", "tool.blur": "G", "tool.eraser": "W", "tool.rectangle": "R",
  "tool.ellipse": "E", "tool.triangle": "T", "tool.polygon": "P",
  "tool.spot.rect": "", "tool.spot.round": "", "tool.spot.ellipse": "", "tool.magnifier": "",
} as const;
export type Action = keyof typeof defaultKeys;
export const actions = Object.keys(defaultKeys) as Action[];
// v1 reports six registration flags; additional configurable actions have no status slot.
const reportedActions: readonly Action[] = ["capture.region", "capture.live", "capture.scroll", "capture.delay", "pin.restore-input", "shortcuts.toggle"];
export const globalActions: readonly Action[] = [...reportedActions, "capture.freeze"];
export interface Chord { key: number; modifiers: number }
export interface Policy {
  bindings: { action: Action; chord: Chord | null }[];
  fullscreen: { enabled: boolean; scope: "games_only" | "all_fullscreen" };
}
export interface Receipt {
  requestId: string; status: "pending" | "unknown" | "rejected" | "conflict" | "applied";
  appliedRevision?: number | null; code?: string;
}
export interface View {
  protocol: string; receiverGeneration: string; active: boolean; revision: number;
  policy: Policy; enabled: boolean; suppressed: boolean; registered: boolean[]; request: Receipt | null;
}
const object = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const id = (v: unknown): v is string => typeof v === "string" && /^[A-Za-z0-9_-]{1,64}$/.test(v);
const safe = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;
function isChord(c: unknown): c is Chord {
  return object(c) && safe(c.key) && ((c.key >= 48 && c.key <= 57) || (c.key >= 65 && c.key <= 90)
    || (c.key >= 112 && c.key <= 122)) && safe(c.modifiers) && c.modifiers <= 7;
}
function allowed(action: Action, { key, modifiers: m }: Chord) {
  if (key === 0x73 && (m & 1)) return false;
  if (globalActions.includes(action)) return Boolean(m & 3) || key >= 0x70;
  return !(m & 1) && key !== 0x73 && !(m === 4 && key === 49)
    && !(m & 2 ? "ACDEHOSVXYZ" : "CDFOQ").includes(String.fromCharCode(key));
}
export function validPolicy(p: unknown): p is Policy {
  if (!object(p) || !object(p.fullscreen) || typeof p.fullscreen.enabled !== "boolean"
    || !(p.fullscreen.scope === "games_only" || p.fullscreen.scope === "all_fullscreen")
    || !Array.isArray(p.bindings) || p.bindings.length > actions.length) return false;
  const seen = new Set<string>();
  if (!p.bindings.every(b => {
    if (!object(b) || typeof b.action !== "string" || !Object.hasOwn(defaultKeys, b.action)
      || seen.has(b.action) || !(b.chord === null || isChord(b.chord))) return false;
    seen.add(b.action);
    return b.chord === null || allowed(b.action as Action, b.chord);
  })) return false;
  for (const domain of [globalActions, actions.filter(a => !globalActions.includes(a))]) {
    const chords = new Set<number>();
    for (const action of domain) {
      const c = effective(p as unknown as Policy, action);
      if (!c) continue;
      const encoded = c.key + 256 * c.modifiers;
      if (chords.has(encoded)) return false;
      chords.add(encoded);
    }
  }
  return true;
}
export function validReceipt(r: unknown): r is Receipt {
  return object(r) && id(r.requestId) && typeof r.status === "string"
    && ["pending", "unknown", "rejected", "conflict", "applied"].includes(r.status)
    && (r.status === "applied" ? safe(r.appliedRevision) && r.code === "applied" : r.appliedRevision == null)
    && (r.code === undefined || id(r.code));
}
export function parseView(v: unknown): View | null {
  if (!object(v) || v.protocol !== "neuro.otter.shortcuts.v1" || !id(v.receiverGeneration) || !safe(v.revision)
    || !validPolicy(v.policy) || typeof v.active !== "boolean" || typeof v.enabled !== "boolean" || typeof v.suppressed !== "boolean"
    || !Array.isArray(v.registered) || v.registered.length !== reportedActions.length || !v.registered.every(b => typeof b === "boolean")
    || !(v.request === null || validReceipt(v.request))) return null;
  return v as unknown as View;
}
export function effective(p: Policy, action: Action): Chord | null {
  const override = p.bindings.find(b => b.action === action);
  if (override) return override.chord;
  if (action === "capture.freeze") {
    const taken = p.bindings.some(b => globalActions.includes(b.action) && b.chord?.key === 49 && b.chord.modifiers === 6);
    return taken ? null : { key: 49, modifiers: 6 };
  }
  return defaultKeys[action] ? { key: defaultKeys[action].charCodeAt(0), modifiers: globalActions.includes(action) ? 2 : 0 } : null;
}
export function label(c: Chord | null) {
  if (!c) return "";
  return [c.modifiers & 2 && "Ctrl", c.modifiers & 1 && "Alt", c.modifiers & 4 && "Shift",
    c.key >= 112 ? `F${c.key - 111}` : String.fromCharCode(c.key)].filter(Boolean).join("+");
}
type Stroke = Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey"> &
  Partial<Pick<KeyboardEvent, "code" | "isComposing" | "getModifierState">>;
export function textInputStroke(e: Stroke) {
  return Boolean(e.isComposing || e.getModifierState?.("AltGraph") || ["Dead", "Process", "Compose"].includes(e.key));
}
export function recordKey(e: Stroke): Chord | null {
  if (e.metaKey || textInputStroke(e)) return null;
  // Shifted punctuation on the number row still uses VK_0..VK_9 on Windows.
  // Prefer the translated key for letters; never infer a key from IME events.
  const key = /^F([1-9]|1[01])$/.test(e.key) ? 111 + Number(e.key.slice(1))
    : /^[a-z0-9]$/i.test(e.key) ? e.key.toUpperCase().charCodeAt(0)
    : e.key.length === 1 && e.code && /^Digit[0-9]$/.test(e.code) ? e.code.charCodeAt(5) : 0;
  return key ? { key, modifiers: Number(e.altKey) + 2 * Number(e.ctrlKey) + 4 * Number(e.shiftKey) } : null;
}
export function samePolicy(a: Policy, b: Policy) {
  return a.fullscreen.enabled === b.fullscreen.enabled && a.fullscreen.scope === b.fullscreen.scope
    && a.bindings.length === b.bindings.length && a.bindings.every(entry => {
      const found = b.bindings.find(other => other.action === entry.action);
      return found !== undefined && label(found.chord) === label(entry.chord);
    });
}
// A matching value alone (or an HTTP 202) never proves a remote write.
export function observe(v: View | undefined, generation: string, revision: number, policy: Policy, requestId: string,
  expired: boolean): Receipt["status"] {
  if (!v || v.receiverGeneration !== generation) return "unknown";
  const r = v.request;
  if (r?.requestId === requestId) {
    if (r.status === "applied") return r.appliedRevision === revision + 1 && v.revision === revision + 1
      && samePolicy(v.policy, policy) ? "applied" : "conflict";
    if (r.status !== "pending") return r.status;
  }
  return expired || !v.active ? "unknown" : "pending";
}
