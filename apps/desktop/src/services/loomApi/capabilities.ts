// Capability Plugin catalog, permission, and lifecycle clients.
import { uiText } from "../../i18n/index.ts";
import { getJson, postJson, putJson } from "./transport.ts";

export type CapabilityLifecycleStatus =
  | "installed_disabled"
  | "approval_required"
  | "activating"
  | "active"
  | "faulted"
  | "disabling"
  | "upgrading"
  | "rolling_back"
  | "uninstalling";

export interface CapabilityInstalledVersion {
  version: string;
  digest: string;
  relativePath: string;
  trustStatus: string;
  installedAt: string;
  requestedPermissions: string[];
}

export interface CapabilityRuntimeFailures {
  count: number;
  windowStartedAtMs?: number;
  lastFailureAtMs?: number;
  restartNotBeforeMs?: number;
}

export interface CapabilityPluginRecord {
  qualifiedId: string;
  publisherId: string;
  packageId: string;
  name: string;
  description: string;
  enabledIntent: boolean;
  status: CapabilityLifecycleStatus;
  runtimeFailures: CapabilityRuntimeFailures;
  activeDigest?: string;
  previousDigest?: string;
  requestedPermissions: string[];
  versions: CapabilityInstalledVersion[];
}

export interface CapabilityPermissionGrant {
  qualifiedId: string;
  packageDigest: string;
  permissions: string[];
  grantedAt: string;
}

export interface CapabilityApiRequirement {
  minimum: string;
  maximum?: string;
  requiredFeatures: string[];
  optionalFeatures: string[];
}

export interface CapabilityHostCompatibility {
  loomCapabilityApi: CapabilityApiRequirement;
  hookExtensionApi: CapabilityApiRequirement;
  surfaceApi?: CapabilityApiRequirement;
}

export interface CapabilityCatalogArtifact {
  url: string;
  sha256: string;
  bytes: number;
}

export interface CapabilityCatalogEntry {
  qualifiedId: string;
  name: string;
  description: string;
  version: string;
  publisher: { id: string; keyId: string };
  package: CapabilityCatalogArtifact & {
    signature: { algorithm: string; keyId: string };
  };
  sbom: CapabilityCatalogArtifact;
  provenance: CapabilityCatalogArtifact;
  hostCompatibility: CapabilityHostCompatibility;
  permissions: string[];
  diskBytes: number;
}

export interface CapabilityCatalogItem {
  entry: CapabilityCatalogEntry;
  compatible: boolean;
  compatibilityDetail?: string | null;
}

export interface CapabilityCatalogSnapshot {
  configured: boolean;
  publisher?: { id: string; keyId: string };
  generatedAt?: string;
  expiresAt?: string;
  packages: CapabilityCatalogItem[];
  diagnostic?: string;
}

export interface CapabilityPluginSnapshot {
  plugins: CapabilityPluginRecord[];
  diskBytesByPlugin: Record<string, number>;
  requiredFeaturesByPlugin?: Record<string, string[]>;
}

export type CapabilitySettingFieldType = "string" | "number" | "boolean" | "enum" | "json";

export interface CapabilitySettingField {
  id: string;
  title?: string;
  payload: {
    type: CapabilitySettingFieldType;
    description?: string;
    default?: unknown;
    options?: string[];
  };
}

export interface CapabilitySettingsDocument {
  schemaVersion: number;
  qualifiedId: string;
  revision: number;
  values: Record<string, unknown>;
}

export interface CapabilitySettingsSnapshot {
  settings: CapabilitySettingsDocument;
  fields: CapabilitySettingField[];
  packageDigest: string;
}

export interface CapabilityInstallReport {
  qualifiedId: string;
  version: string;
  digest: string;
  packageDir: string;
  trustStatus: string;
  installedFiles: string[];
}

const pluginPath = (qualifiedId: string, action: string) =>
  `/v1/capability-plugins/${encodeURIComponent(qualifiedId)}/${action}`;

const strings = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === "string");

export async function listCapabilityPlugins(baseUrl: string, signal?: AbortSignal): Promise<CapabilityPluginSnapshot> {
  const response = await getJson<Partial<CapabilityPluginSnapshot>>(baseUrl, "/v1/capability-plugins", signal);
  if (response.plugins !== undefined && (!Array.isArray(response.plugins) || response.plugins.some((plugin) =>
    typeof plugin?.qualifiedId !== "string" || typeof plugin.name !== "string" ||
    !strings(plugin.requestedPermissions) || !Number.isInteger(plugin.runtimeFailures?.count) ||
    !Array.isArray(plugin.versions) || plugin.versions.some((version) =>
      !version?.digest || typeof version.version !== "string" || !strings(version.requestedPermissions))
  ))) throw new Error(uiText("settings.capabilities.error.loadInstalledFailed"));
  return {
    plugins: Array.isArray(response.plugins) ? response.plugins : [],
    diskBytesByPlugin: response.diskBytesByPlugin ?? {},
    ...(response.requiredFeaturesByPlugin ? { requiredFeaturesByPlugin: response.requiredFeaturesByPlugin } : {}),
  };
}

export async function listCapabilityGrants(baseUrl: string, signal?: AbortSignal): Promise<CapabilityPermissionGrant[]> {
  const response = await getJson<{ grants?: CapabilityPermissionGrant[] }>(
    baseUrl,
    "/v1/capability-plugins/grants",
    signal,
  );
  if (!Array.isArray(response.grants) || response.grants.some((grant) =>
    typeof grant?.qualifiedId !== "string" || typeof grant.packageDigest !== "string" ||
    !strings(grant.permissions)
  )) throw new Error(uiText("settings.capabilities.permissionUnknown"));
  return response.grants;
}

export async function getCapabilityCatalog(baseUrl: string, signal?: AbortSignal): Promise<CapabilityCatalogSnapshot> {
  const response = await getJson<Partial<CapabilityCatalogSnapshot>>(
    baseUrl,
    "/v1/capability-plugins/catalog",
    signal,
  );
  // Only the daemon verifies the signed catalog. Reject malformed presentation
  // data here instead of letting a broken package crash the installed tab.
  const packages = response.configured === false ? [] : response.packages;
  if (typeof response.configured !== "boolean" || !Array.isArray(packages) || packages.some((item) => {
    const entry = item?.entry;
    const api = entry?.hostCompatibility?.loomCapabilityApi;
    return typeof item?.compatible !== "boolean" || typeof entry?.qualifiedId !== "string" ||
      typeof entry.name !== "string" || typeof entry.version !== "string" ||
      typeof entry.publisher?.id !== "string" || !Number.isSafeInteger(entry.package?.bytes) ||
      !Number.isSafeInteger(entry.diskBytes) || !strings(api?.requiredFeatures) || !strings(api?.optionalFeatures) ||
      !strings(entry.permissions) || typeof entry.description !== "string" ||
      (item.compatibilityDetail != null && typeof item.compatibilityDetail !== "string");
  })) {
    throw new Error(uiText("settings.capabilities.error.catalogFailed"));
  }
  return {
    ...response,
    configured: response.configured,
    packages,
  };
}

export async function installLocalCapability(
  baseUrl: string,
  zipBase64: string,
): Promise<CapabilityInstallReport> {
  const response = await postJson<{ package?: CapabilityInstallReport }>(
    baseUrl,
    "/v1/capability-plugins/install",
    { zipBase64 },
  );
  if (!response.package) throw new Error(uiText("settings.capabilities.api.missingInstalledPackage"));
  return response.package;
}

export async function installCatalogCapability(
  baseUrl: string,
  qualifiedId: string,
): Promise<CapabilityInstallReport> {
  const response = await postJson<{ package?: CapabilityInstallReport }>(
    baseUrl,
    "/v1/capability-plugins/catalog/install",
    { qualifiedId },
  );
  if (!response.package) throw new Error(uiText("settings.capabilities.api.missingCatalogInstall"));
  return response.package;
}

export async function approveCapabilityPermissions(
  baseUrl: string,
  qualifiedId: string,
  digest: string,
  permissions: string[],
): Promise<void> {
  await postJson(baseUrl, pluginPath(qualifiedId, "approve"), { digest, permissions });
}

const mutateCapability = async (
  baseUrl: string,
  qualifiedId: string,
  action: string,
  body: unknown = {},
): Promise<CapabilityPluginRecord> => {
  const response = await postJson<{ plugin?: CapabilityPluginRecord }>(
    baseUrl,
    pluginPath(qualifiedId, action),
    body,
  );
  if (!response.plugin) throw new Error(uiText("settings.capabilities.api.missingPluginState"));
  return response.plugin;
};

export const enableCapability = (baseUrl: string, qualifiedId: string, digest?: string) =>
  mutateCapability(baseUrl, qualifiedId, "enable", digest ? { digest } : {});

export const disableCapability = (baseUrl: string, qualifiedId: string) =>
  mutateCapability(baseUrl, qualifiedId, "disable");

export const upgradeCapability = (baseUrl: string, qualifiedId: string, digest: string) =>
  mutateCapability(baseUrl, qualifiedId, "upgrade", { digest });

export const rollbackCapability = (baseUrl: string, qualifiedId: string) =>
  mutateCapability(baseUrl, qualifiedId, "rollback");

export const uninstallCapability = (baseUrl: string, qualifiedId: string) =>
  mutateCapability(baseUrl, qualifiedId, "uninstall");

export const getCapabilitySettings = async (
  baseUrl: string,
  qualifiedId: string,
  signal?: AbortSignal,
): Promise<CapabilitySettingsSnapshot> => {
  const response = await getJson<CapabilitySettingsSnapshot>(
    baseUrl,
    pluginPath(qualifiedId, "settings"),
    signal,
  );
  return { ...response, fields: Array.isArray(response.fields) ? response.fields : [] };
};

export const saveCapabilitySettings = async (
  baseUrl: string,
  qualifiedId: string,
  expectedRevision: number,
  packageDigest: string,
  values: Record<string, unknown>,
): Promise<CapabilitySettingsDocument> => {
  const response = await putJson<{ settings?: CapabilitySettingsDocument }>(
    baseUrl,
    pluginPath(qualifiedId, "settings"),
    { expectedRevision, packageDigest, values },
  );
  if (!response.settings) throw new Error(uiText("settings.capabilities.api.missingPluginSettings"));
  return response.settings;
};
