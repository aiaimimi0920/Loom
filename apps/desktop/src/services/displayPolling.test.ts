import assert from "node:assert/strict";
import test from "node:test";
import { setNativeDisplayVisible, startSerialDisplayPolling } from "./displayPolling.ts";

test("serial display reads stop when hidden, coalesce restore in flight and never rearm after teardown", async () => {
  const document = Object.assign(new EventTarget(), { hidden: true });
  let next = 0, calls = 0;
  const timers = new Map<number, () => void>();
  const window = {
    setTimeout(callback: () => void, delay: number) {
      assert.equal(delay, 500);
      timers.set(++next, callback);
      return next;
    },
    clearTimeout(id: number) { timers.delete(id); },
  };
  const releases: Array<() => void> = [];
  const dom = (hidden: boolean) => {
    document.hidden = hidden;
    document.dispatchEvent(new Event("visibilitychange"));
  };
  const release = async () => { releases.shift()!(); await Promise.resolve(); };
  const saved = ["window", "document"].map(k => Object.getOwnPropertyDescriptor(globalThis, k));
  Object.defineProperties(globalThis, {
    window: { configurable: true, value: window }, document: { configurable: true, value: document },
  });
  let stop = () => {};
  try {
    stop = startSerialDisplayPolling(() => {
      calls++;
      return new Promise<void>(resolve => releases.push(resolve));
    }, 500);
    assert.equal(calls, 0);
    dom(false);
    assert.equal(calls, 1);
    setNativeDisplayVisible(false); dom(true);
    setNativeDisplayVisible(true); dom(false); dom(true); dom(false);
    assert.equal(calls, 1);
    await release();
    assert.equal(calls, 2);
    assert.equal(timers.size, 0);
    await release();
    assert.equal(timers.size, 1);
    setNativeDisplayVisible(false);
    assert.equal(timers.size, 0);
    dom(true); dom(false);
    assert.equal(calls, 2);
    setNativeDisplayVisible(true);
    assert.equal(calls, 3);
    stop();
    await release();
    dom(true); dom(false);
    assert.equal(calls, 3);
    assert.equal(timers.size, 0);
  } finally {
    stop();
    setNativeDisplayVisible(true);
    ["window", "document"].forEach((key, index) => {
      if (saved[index]) Object.defineProperty(globalThis, key, saved[index]!);
      else Reflect.deleteProperty(globalThis, key);
    });
  }
});
