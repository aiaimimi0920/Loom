import { test } from "node:test";
import assert from "node:assert/strict";
import { effective, label, observe, parseView, recordKey, validPolicy, validReceipt, type View } from "./shortcutPolicy.ts";

const view: View = { protocol: "neuro.otter.shortcuts.v1", receiverGeneration: "gen", revision: 1, active: true,
  policy: { bindings: [], fullscreen: { enabled: false, scope: "games_only" } }, registered: [true, true, true, false, false, false],
  enabled: true, suppressed: false, request: { requestId: "abc", status: "applied", appliedRevision: 1, code: "applied" } };
test("policy readback is bounded and preserves unbinding vs default", () => {
  assert.ok(parseView(view));
  assert.equal(label(effective(view.policy, "capture.scroll")), "Ctrl+3");
  assert.equal(effective(view.policy,"capture.delay"),null);
  assert.equal(effective(view.policy, "pin.restore-input"), null);
  assert.equal(effective(view.policy, "shortcuts.toggle"), null);
  assert.equal(parseView({ ...view, registered: [true, true, true, false] }), null);
  assert.equal(effective({ ...view.policy, bindings: [{ action: "capture.scroll", chord: null }] }, "capture.scroll"), null);
  assert.equal(parseView({ ...view, registered: ["true", ...view.registered.slice(1)] }), null);
  assert.equal(parseView({ ...view, revision: 2 ** 53 }), null);
  assert.equal(validPolicy({ ...view.policy, bindings: [{ action: "__proto__", chord: null }] }), false);
  assert.equal(recordKey({ key: "Escape", shiftKey: false, ctrlKey: false, altKey: false, metaKey: false }), null);
});
test("freeze defaults yield to existing global overrides, not explicit collisions", () => {
  const action = "capture.freeze";
  assert.equal(label(effective(view.policy, action)), "Ctrl+Shift+1");
  const chord = { key: 49, modifiers: 6 };
  const old = { ...view.policy, bindings: [{ action: "capture.delay" as const, chord }] };
  assert.ok(validPolicy(old));
  assert.equal(effective(old, action), null);
  assert.ok(!validPolicy({ ...old, bindings: [...old.bindings, { action, chord }] }));
  assert.equal(effective({ ...old, bindings: [{ action, chord: null }] }, action), null);
});
test("only exact target generation, request, revision and persisted policy prove success", () => {
  const check = (v: View, expired = false) => observe(v, "gen", 0, view.policy, "abc", expired);
  assert.equal(check(view), "applied");
  assert.equal(check({ ...view, receiverGeneration: "other" }), "unknown");
  assert.equal(check({ ...view, request: null }), "pending");
  assert.equal(check({ ...view, request: null }, true), "unknown");
  assert.equal(check({ ...view, request: { ...view.request!, requestId: "xyz" } }, true), "unknown");
  assert.equal(check({ ...view, revision: 2 }), "conflict");
  assert.equal(check({ ...view, policy: { ...view.policy, fullscreen: { enabled: true, scope: "all_fullscreen" } } }), "conflict");
});
test("wire enums reject non-string JSON values without coercion", () => {
  for (const scope of [["games_only"], null, {}, 0]) {
    assert.equal(validPolicy({ bindings: [], fullscreen: { enabled: true, scope } }), false);
  }
  for (const status of [["applied"], ["pending"], {}, null, false]) {
    assert.equal(validReceipt({ requestId: "abc", status }), false);
  }
});
test("shifted digit bindings preserve Windows VKs without consuming composition or layout letters", () => {
  const stroke = { key: "!", code: "Digit1", ctrlKey: true, shiftKey: true, altKey: false, metaKey: false };
  assert.equal(label(recordKey(stroke)), "Ctrl+Shift+1");
  assert.equal(label(recordKey({ ...stroke, key: "a", code: "KeyQ" })), "Ctrl+Shift+A");
  for (const key of ["Dead", "Compose", "Process", "Unidentified", ""]) assert.equal(recordKey({ ...stroke, key }), null);
  assert.equal(recordKey({ ...stroke, isComposing: true }), null);
  assert.equal(recordKey({ ...stroke, altKey: true, getModifierState: k => k === "AltGraph" }), null);
  assert.equal(recordKey({ ...stroke, code: "Numpad1" }), null);
});
test("new tools can consume unbound shortcuts, but never reserved or conflicting chords", () => {
  const item = (action: string, key: number, modifiers: number) => ({ action, chord: { key, modifiers } });
  const check = (...bindings: unknown[]) => validPolicy({ ...view.policy, bindings });
  for (const action of ["tool.spot.rect", "tool.spot.round", "tool.spot.ellipse", "tool.magnifier"]) {
    assert.ok(check(item(action, 0x74, 0)));
    assert.ok(!check(item(action, 66, 0)));
    assert.ok(check({ action: "tool.brush", chord: null }, item(action, 66, 0)));
    assert.ok(!check(item(action, 67, 2)));
  }
  assert.ok(!check(item("capture.delay", 52, 0)));
  assert.ok(!check(item("capture.delay", 0x73, 1)));
  assert.ok(check(item("capture.delay", 52, 2)));
});
