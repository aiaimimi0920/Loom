// Owns explicit Capability Plugin lifecycle operations outside settings autosave.
import { uiFormat, uiText } from "../../../i18n/index.ts";
import {
  approveCapabilityPermissions,
  type CapabilityCatalogItem,
  type CapabilityCatalogSnapshot,
  type CapabilityInstalledVersion,
  type CapabilityPluginRecord,
  type CapabilityPluginSnapshot,
  disableCapability,
  enableCapability,
  getCapabilityCatalog,
  installCatalogCapability,
  installLocalCapability,
  listCapabilityGrants,
  listCapabilityPlugins,
  rollbackCapability,
  uninstallCapability,
  upgradeCapability,
} from "../../../services/loomApi";
import { pushAppToast, requestAppConfirmation } from "../../feedback/AppFeedback";
import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { useCapabilityRead } from "./useCapabilityRead";

const MAX_LOCAL_CAPABILITY_BYTES = 8 * 1024 * 1024;
const EMPTY_PLUGINS: CapabilityPluginSnapshot = { plugins: [], diskBytesByPlugin: {} };
const EMPTY_CATALOG: CapabilityCatalogSnapshot = { configured: false, packages: [] };

export type CapabilityPermissionAction = "enable" | "upgrade" | "rollback";

export interface CapabilityPermissionReview {
  qualifiedId: string;
  name: string;
  digest: string;
  version: string;
  publisherId: string;
  permissions: string[];
  action: CapabilityPermissionAction;
}

const newestVersion = (plugin: CapabilityPluginRecord): CapabilityInstalledVersion | null =>
  plugin.versions.reduce<CapabilityInstalledVersion | null>((newest, candidate) => {
    if (!newest) return candidate;
    const installedOrder = Date.parse(candidate.installedAt) - Date.parse(newest.installedAt);
    if (Number.isFinite(installedOrder) && installedOrder !== 0) {
      return installedOrder > 0 ? candidate : newest;
    }
    return candidate.version.localeCompare(newest.version, undefined, { numeric: true }) > 0
      ? candidate
      : newest;
  }, null);

const versionForDigest = (plugin: CapabilityPluginRecord, digest?: string) =>
  digest ? plugin.versions.find((version) => version.digest === digest) ?? null : newestVersion(plugin);

const capabilityFileDataUrl = async (file: File): Promise<string> => {
  if (!file.name.toLocaleLowerCase().endsWith(".zip")) {
    throw new Error(uiText("settings.capabilities.error.zipExtensionRequired"));
  }
  if (file.size === 0 || file.size > MAX_LOCAL_CAPABILITY_BYTES) {
    throw new Error(uiText("settings.capabilities.error.zipSizeRange"));
  }
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  for (let offset = 0; offset < bytes.length; offset += 32_768) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + 32_768));
  }
  return `data:application/zip;base64,${btoa(binary)}`;
};

// Mounted only for one online service. The panel keys the whole editing session by URL.
export function useCapabilityExtensionsController(baseUrl: string) {
  const installed = useCapabilityRead(baseUrl, listCapabilityPlugins);
  const permissions = useCapabilityRead(baseUrl, listCapabilityGrants);
  const directory = useCapabilityRead(baseUrl, getCapabilityCatalog);
  const snapshot = installed.value ?? EMPTY_PLUGINS;
  const catalog = directory.value ?? EMPTY_CATALOG;
  const writable = installed.phase === "ready" && permissions.phase === "ready";
  const catalogReady = directory.phase === "ready" && catalog.configured;
  const [busyPluginId, setBusyPluginId] = useState<string | null>(null);
  const [permissionReview, setPermissionReview] = useState<CapabilityPermissionReview | null>(null);
  const operationRef = useRef(false);
  const mountedRef = useRef(true);
  useLayoutEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);
  const isCurrent = useCallback(() => mountedRef.current, []);
  const refreshInstalled = installed.retry;
  const refreshGrants = permissions.retry;

  const runMutation = useCallback(async <T,>(
    qualifiedId: string,
    operation: () => Promise<T>,
  ) => {
    if (!isCurrent() || !writable || operationRef.current) return null;
    operationRef.current = true;
    setBusyPluginId(qualifiedId);
    try {
      const result = await operation();
      if (!isCurrent()) return null;
      const [plugins, grants] = await Promise.all([refreshInstalled(), refreshGrants()]);
      return isCurrent() ? { result, plugins, grants } : null;
    } catch (error) {
      if (isCurrent()) {
        pushAppToast({
          level: "error",
          text: error instanceof Error ? error.message : uiText("settings.capabilities.error.operationFailed"),
        });
      }
      return null;
    } finally {
      operationRef.current = false;
      if (isCurrent()) setBusyPluginId(null);
    }
  }, [isCurrent, writable, refreshInstalled, refreshGrants]);

  const queueReview = useCallback((
    plugin: CapabilityPluginRecord | undefined,
    version: CapabilityInstalledVersion,
    action: CapabilityPermissionAction,
  ) => {
    setPermissionReview({
      qualifiedId: plugin?.qualifiedId ?? "",
      name: plugin?.name || plugin?.qualifiedId || uiText("settings.capabilities.fallbackName"),
      digest: version.digest,
      version: version.version,
      publisherId: plugin?.publisherId || "",
      permissions: version.requestedPermissions,
      action,
    });
  }, []);

  const install = useCallback(async (
    id: string,
    operation: () => ReturnType<typeof installLocalCapability>,
    source: "catalog" | "local",
  ) => {
    const outcome = await runMutation(id, operation);
    if (!outcome) return;
    const { result: report, plugins, grants } = outcome;
    if (!plugins || !grants) {
      pushAppToast({ level: "warning", text: uiText("settings.capabilities.error.installedRefreshFailed") });
      return;
    }
    const plugin = plugins.plugins.find((entry) => entry.qualifiedId === report.qualifiedId);
    const version = plugin?.versions.find((entry) => entry.digest === report.digest);
    if (!plugin || !version) {
      pushAppToast({ level: "warning", text: uiText("settings.capabilities.error.missingPendingVersion") });
      return;
    }
    const existing = snapshot.plugins.find((entry) => entry.qualifiedId === report.qualifiedId);
    queueReview(plugin, version, existing?.activeDigest ? "upgrade" : "enable");
    const key = source === "catalog" ? "settings.capabilities.toast.catalogInstalled" : "settings.capabilities.toast.localInstalled";
    pushAppToast({ level: "info", text: uiFormat(key, { name: plugin.name }) });
  }, [queueReview, runMutation, snapshot.plugins]);

  const installFromCatalog = (item: CapabilityCatalogItem) => {
    if (!catalogReady || !item.compatible || !catalog.packages.includes(item)) return;
    const id = item.entry.qualifiedId;
    return install(id, () => installCatalogCapability(baseUrl, id), "catalog");
  };

  const installFromFile = (file: File) => install(file.name, async () => {
    const dataUrl = await capabilityFileDataUrl(file);
    if (!isCurrent()) throw new DOMException("Session closed", "AbortError");
    return installLocalCapability(baseUrl, dataUrl);
  }, "local");

  const requestEnable = useCallback((plugin: CapabilityPluginRecord) => {
    const version = versionForDigest(plugin);
    if (version) queueReview(plugin, version, plugin.activeDigest ? "upgrade" : "enable");
  }, [queueReview]);

  const requestRollback = useCallback((plugin: CapabilityPluginRecord) => {
    const version = versionForDigest(plugin, plugin.previousDigest);
    if (version) queueReview(plugin, version, "rollback");
  }, [queueReview]);

  const confirmPermissionReview = useCallback(async () => {
    const review = permissionReview;
    if (!review) return;
    const result = await runMutation(review.qualifiedId, async () => {
      if (review.permissions.length > 0) {
        await approveCapabilityPermissions(
          baseUrl,
          review.qualifiedId,
          review.digest,
          review.permissions,
        );
        if (!isCurrent()) return;
      }
      if (review.action === "upgrade") {
        return await upgradeCapability(baseUrl, review.qualifiedId, review.digest);
      }
      if (review.action === "rollback") {
        return await rollbackCapability(baseUrl, review.qualifiedId);
      }
      return await enableCapability(baseUrl, review.qualifiedId, review.digest);
    });
    if (!result) return;
    setPermissionReview(null);
    const toastKey = review.action === "upgrade"
      ? "settings.capabilities.toast.upgraded"
      : review.action === "rollback"
        ? "settings.capabilities.toast.rolledBack"
        : "settings.capabilities.toast.enabled";
    pushAppToast({ level: "info", text: uiFormat(toastKey, { name: review.name }) });
  }, [baseUrl, isCurrent, permissionReview, runMutation]);

  const disable = useCallback(async (plugin: CapabilityPluginRecord) => {
    const result = await runMutation(plugin.qualifiedId, () => disableCapability(baseUrl, plugin.qualifiedId));
    if (result) {
      pushAppToast({
        level: "info",
        text: uiFormat("settings.capabilities.toast.disabled", { name: plugin.name }),
      });
    }
  }, [baseUrl, runMutation]);

  const uninstall = useCallback(async (plugin: CapabilityPluginRecord) => {
    const accepted = await requestAppConfirmation({
      title: uiText("settings.capabilities.uninstallConfirmTitle"),
      message: uiFormat("settings.capabilities.uninstallConfirmBody", { name: plugin.name }),
      confirmLabel: uiText("settings.capabilities.uninstallAction"),
    });
    if (!accepted) return;
    const result = await runMutation(plugin.qualifiedId, () => uninstallCapability(baseUrl, plugin.qualifiedId));
    if (result) {
      pushAppToast({
        level: "info",
        text: uiFormat("settings.capabilities.toast.uninstalled", { name: plugin.name }),
      });
    }
  }, [baseUrl, runMutation]);

  return {
    busyPluginId,
    catalog,
    confirmPermissionReview,
    disable,
    grants: permissions.value,
    permissions,
    installed,
    directory,
    isCurrent,
    writable,
    catalogReady,
    installFromCatalog,
    installFromFile,
    permissionReview,
    requestEnable,
    requestRollback,
    setPermissionReview,
    snapshot,
    uninstall,
  };
}
