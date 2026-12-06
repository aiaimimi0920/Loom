import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
const shellSource = readFileSync(new URL("../components/app/appShell.tsx", import.meta.url), "utf8");

test("the shell exposes workflows inside Canvas, not as a separate workspace", () => {
  const navigation = shellSource.match(/export const navigationItems\b[^=]*=\s*\[([\s\S]*?)\];/)?.[1];
  assert.ok(navigation, "shell navigation catalog is missing");
  assert.deepEqual(
    [...navigation.matchAll(/createNavigationItem\(\s*"([^"]+)"/g)].map(([, id]) => id),
    ["mcp", "registry", "otter-bridge", "devices", "settings", "account"],
  );
  assert.match(
    appSource,
    /activeSection === "otter-bridge"\s*&&\s*\(\s*<OtterBridgePanel\b/,
  );
  assert.doesNotMatch(appSource, /activeSection === "workflows"/);
});

test("serializes desktop snapshot refreshes and does not subscribe an offline instance to Otter Bridge", () => {
  assert.match(appSource, /const snapshotSingleFlight = useRef\(createSingleFlightGate\(\)\);/);
  assert.match(appSource, /await refreshSharedSnapshot\(\{/);
  assert.match(appSource, /flight: snapshotSingleFlight\.current,/);
  assert.match(appSource, /latest: snapshotRequestGate\.current,/);
  assert.match(appSource, /signal: abortSignal,/);
  assert.match(
    appSource,
    /snapshot\.connectionState !== "online"[\s\S]*?startOtterBridgeWorkflowSync\(\{[\s\S]*?snapshot\.connectionState\]\);/,
  );
  assert.doesNotMatch(appSource, /void refresh\(\);\s*void startLocalService\(\);/);
  assert.match(appSource, /otterCanvasRefreshTrigger === null \|\| activeSection !== "otter-bridge"/);
});
