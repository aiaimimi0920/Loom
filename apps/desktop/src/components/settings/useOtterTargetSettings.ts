// Synchronizes Otter target-device selection ("all" or per-device) with language, general preferences, full-screen DND, and device shortcut policies.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { parsePersistedDisplayLanguage, uiText } from "../../i18n/index.ts";
import { listManagedDevices } from "../../services/loomApi/otter.ts";
import { listOtterLocaleDevices, requestOtterLocale } from "../../services/loomApi/otterLocale.ts";
import type { LoomManagedDevice } from "../../services/loomApi/otterTypes.ts";
import { parseView, validPolicy, validReceipt, type Action, type Policy, type View } from "../../services/loomApi/shortcutPolicy.ts";
import { postJson } from "../../services/loomApi/transport.ts";
import { selectCanonicalOtterLocaleDevices } from "../../services/managedDeviceGroups.ts";
import { randomId } from "../../services/randomId.ts";
import { startDisplayPolling } from "../../services/displayPolling.ts";
import { pushAppToast } from "../feedback/AppFeedback";
import { useSettingsNavigation } from "./SettingsNavigation";

export type FullscreenDndMode = "games" | "all" | "off";

interface OtterDeviceSnapshot {
  id: string;
  name: string;
  isLoomHost?: boolean;
  localeDevice?: LoomManagedDevice;
  shortcutView?: View;
}

const LOCAL_DEVICE_PREFS_KEY = "loom.otterDeviceGeneralOverrides.v1";

interface LocalDeviceGeneralOverride {
  theme?: string;
  closeToTray?: boolean;
  dnd?: FullscreenDndMode;
}

function notifyRequests(results: readonly PromiseSettledResult<boolean>[]) {
  const confirmed = results.filter((result) => result.status === "fulfilled" && result.value).length;
  pushAppToast({
    level: confirmed > 0 && confirmed === results.length ? "info" : "warning",
    text: uiText(confirmed === 0 ? "settings.otterTarget.requestUnconfirmedToast"
      : confirmed < results.length ? "settings.otterTarget.requestPartialToast"
      : "settings.otterTarget.requestSubmittedToast"),
  });
}

function readLocalOverrides(): Record<string, LocalDeviceGeneralOverride> {
  if (typeof window === "undefined") return {};
  try {
    const raw = window.localStorage.getItem(LOCAL_DEVICE_PREFS_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    return parsed && typeof parsed === "object" && !Array.isArray(parsed)
      ? (parsed as Record<string, LocalDeviceGeneralOverride>)
      : {};
  } catch {
    return {};
  }
}

function writeLocalOverrides(next: Record<string, LocalDeviceGeneralOverride>) {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(LOCAL_DEVICE_PREFS_KEY, JSON.stringify(next));
  } catch {
    // Ignore storage quota errors in restricted environments.
  }
}

export function dndModeFromPolicy(policy?: Policy | null): FullscreenDndMode {
  if (!policy) return "games";
  if (!policy.fullscreen.enabled) return "off";
  return policy.fullscreen.scope === "all_fullscreen" ? "all" : "games";
}

export function fullscreenPolicyFromDndMode(mode: FullscreenDndMode): Policy["fullscreen"] {
  if (mode === "off") return { enabled: false, scope: "games_only" };
  return { enabled: true, scope: mode === "all" ? "all_fullscreen" : "games_only" };
}

export function useOtterTargetSettings({
  baseUrl,
  online,
  active,
  fallbackLanguage,
  hookTheme,
  hookCloseToTray,
  onUpdateGlobalGeneral,
}: {
  baseUrl: string;
  online: boolean;
  active: boolean;
  fallbackLanguage: string;
  hookTheme: string;
  hookCloseToTray: boolean;
  onUpdateGlobalGeneral: (patch: { theme?: string; closeToTray?: boolean }) => void;
}) {
  const navigation = useSettingsNavigation();
  const otterTarget = navigation?.otterTarget ?? "all";
  const setNavDevices = navigation?.setOtterDevices;
  const [devices, setDevices] = useState<OtterDeviceSnapshot[]>([]);
  const [overrides, setOverrides] = useState<Record<string, LocalDeviceGeneralOverride>>(() => readLocalOverrides());
  const [busy, setBusy] = useState(false);
  const epoch = useRef(0);
  const reading = useRef(false);

  const refreshDevices = useCallback(async () => {
    if (!active || !online || reading.current) return;
    const currentEpoch = epoch.current;
    reading.current = true;
    try {
      const [managedRes, localeRes] = await Promise.allSettled([
        listManagedDevices(baseUrl),
        listOtterLocaleDevices(baseUrl),
      ]);
      if (currentEpoch !== epoch.current) return;
      const byId = new Map<string, OtterDeviceSnapshot>();
      if (managedRes.status === "fulfilled") {
        for (const dev of managedRes.value.devices) {
          if (dev.approval !== "approved" || dev.enabled === false) continue;
          const view = parseView(dev.shortcuts) ?? undefined;
          byId.set(dev.id, { id: dev.id, name: dev.name, isLoomHost: dev.isLocal, shortcutView: view });
        }
      }
      if (localeRes.status === "fulfilled") {
        for (const locDev of selectCanonicalOtterLocaleDevices(localeRes.value)) {
          const existing = byId.get(locDev.id);
          byId.set(locDev.id, {
            id: locDev.id,
            name: existing?.name || locDev.name,
            isLoomHost: existing?.isLoomHost,
            shortcutView: existing?.shortcutView,
            localeDevice: locDev,
          });
        }
      }
      const nextList = Array.from(byId.values());
      const duplicateNames = new Set(
        nextList.map((d) => d.name).filter((name, index, arr) => arr.indexOf(name) !== index),
      );
      setDevices(nextList);
      setNavDevices?.(
        nextList.map((d) => ({
          id: d.id,
          name: duplicateNames.has(d.name) ? `${d.name} (${d.id})` : d.name,
          isLoomHost: d.isLoomHost,
        })),
      );
    } finally {
      reading.current = false;
    }
  }, [active, baseUrl, online, setNavDevices]);

  useEffect(() => {
    epoch.current += 1;
    if (!active || !online) return;
    const stop = startDisplayPolling(refreshDevices, 3_000, refreshDevices);
    return () => {
      epoch.current += 1;
      stop();
    };
  }, [active, online, refreshDevices]);

  const targetDevices = useMemo(
    () => (otterTarget === "all" ? devices : devices.filter((d) => d.id === otterTarget)),
    [devices, otterTarget],
  );

  const primaryTarget = targetDevices[0] ?? devices[0];
  const deviceOverride = otterTarget !== "all" ? overrides[otterTarget] : overrides.__all__;

  const saveOverridePatch = useCallback(
    (patch: LocalDeviceGeneralOverride) => {
      setOverrides((current) => {
        const next = { ...current };
        if (otterTarget === "all") {
          next.__all__ = { ...next.__all__, ...patch };
          for (const key of Object.keys(next)) {
            if (key !== "__all__") next[key] = { ...next[key], ...patch };
          }
        } else {
          next[otterTarget] = { ...next[otterTarget], ...patch };
        }
        writeLocalOverrides(next);
        return next;
      });
    },
    [otterTarget],
  );

  const currentLanguage = parsePersistedDisplayLanguage(
    primaryTarget?.localeDevice?.locale?.language ?? fallbackLanguage,
  );
  const currentTheme = deviceOverride?.theme ?? hookTheme;
  const currentCloseToTray = deviceOverride?.closeToTray ?? hookCloseToTray;
  const currentDnd: FullscreenDndMode = primaryTarget?.shortcutView
    ? dndModeFromPolicy(primaryTarget.shortcutView.policy)
    : (deviceOverride?.dnd ?? "games");

  const changeLanguage = async (nextLang: string) => {
    const normalized = parsePersistedDisplayLanguage(nextLang);
    if (!online || targetDevices.length === 0) {
      notifyRequests([]);
      return;
    }
    const version = epoch.current;
    setBusy(true);
    try {
      const results = await Promise.allSettled(
        targetDevices.map(async (dev) => {
          const locale = dev.localeDevice?.locale;
          if (!locale?.active) return false;
          const wireLang =
            locale.supportedLanguages.find((candidate) => parsePersistedDisplayLanguage(candidate) === normalized) ??
            normalized;
          if (wireLang === locale.language) return true;
          if (!locale.supportedLanguages.includes(wireLang)) return false;
          const request = {
            requestId: randomId(),
            receiverGeneration: locale.receiverGeneration,
            expectedRevision: locale.revision,
            language: wireLang,
          };
          const { request: receipt } = await requestOtterLocale(baseUrl, dev.id, request);
          return receipt?.requestId === request.requestId
            && receipt.receiverGeneration === request.receiverGeneration
            && receipt.expectedRevision === request.expectedRevision
            && receipt.language === request.language
            && (receipt.status === "pending" || receipt.status === "applied");
        }),
      );
      if (version !== epoch.current) return;
      await refreshDevices();
      if (version === epoch.current) notifyRequests(results);
    } finally {
      setBusy(false);
    }
  };

  const changeTheme = (theme: string) => {
    saveOverridePatch({ theme });
    if (otterTarget === "all" || devices.length <= 1) {
      onUpdateGlobalGeneral({ theme });
    }
    pushAppToast({ level: "info", text: uiText("settings.otterTarget.localPreferenceToast") });
  };

  const changeCloseToTray = (closeToTray: boolean) => {
    saveOverridePatch({ closeToTray });
    if (otterTarget === "all" || devices.length <= 1) {
      onUpdateGlobalGeneral({ closeToTray });
    }
    pushAppToast({ level: "info", text: uiText("settings.otterTarget.localPreferenceToast") });
  };

  const dispatchShortcutPolicyMutation = useCallback(
    async (mutate: (policy: Policy) => Policy) => {
      if (!online || targetDevices.length === 0) return [];
      const results = await Promise.allSettled(
        targetDevices.map(async (dev) => {
          const view = dev.shortcutView;
          if (!view?.active) return false;
          const nextPolicy = mutate(view.policy);
          if (!validPolicy(nextPolicy)) return false;
          const requestId = randomId();
          const receipt = await postJson<unknown>(baseUrl, `/v1/devices/${encodeURIComponent(dev.id)}/shortcut-requests`, {
            requestId,
            receiverGeneration: view.receiverGeneration,
            expectedRevision: view.revision,
            policy: nextPolicy,
          });
          return validReceipt(receipt) && receipt.requestId === requestId
            && (receipt.status === "pending" || receipt.status === "applied");
        }),
      );
      await refreshDevices();
      return results;
    },
    [baseUrl, online, refreshDevices, targetDevices],
  );

  const changeFullscreenDnd = async (mode: FullscreenDndMode) => {
    const version = epoch.current;
    const results = await dispatchShortcutPolicyMutation((policy) => ({
      ...policy,
      fullscreen: fullscreenPolicyFromDndMode(mode),
    }));
    if (version === epoch.current) notifyRequests(results);
  };

  const syncPolicyActionChord = useCallback(
    async (action: Action, chord: { key: number; modifiers: number } | null) => {
      await dispatchShortcutPolicyMutation((policy) => ({
        ...policy,
        bindings: [...policy.bindings.filter((entry) => entry.action !== action), { action, chord }],
      }));
    },
    [dispatchShortcutPolicyMutation],
  );

  const resetPolicyBindings = useCallback(async () => {
    await dispatchShortcutPolicyMutation((policy) => ({
      ...policy,
      bindings: [],
    }));
  }, [dispatchShortcutPolicyMutation]);

  return {
    otterTarget,
    devices,
    busy,
    currentLanguage,
    currentTheme,
    currentCloseToTray,
    currentDnd,
    changeLanguage,
    changeTheme,
    changeCloseToTray,
    changeFullscreenDnd,
    syncPolicyActionChord,
    resetPolicyBindings,
  };
}
