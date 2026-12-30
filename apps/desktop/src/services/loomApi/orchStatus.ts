// Allowlist the public parts of both daemon views. Enrollment alone never grants compute.
import type { OtterComputeCommand, OtterComputeFleet } from "./orchOtter.ts";

const registrations = ["signed_out", "unregistered", "enrolled", "halted", "connected"] as const;
const phases = ["disabled", "offline", "preparing", "prepared", "starting", "stopping", "failed", "connected", "reconnecting"] as const;
const updates = ["checking", "draining", "switching", "recovering", "current", "restored", "busy", "failed"] as const;
const platform = /^(windows|linux|macos)-(x86_64|aarch64)$/;

export interface OrchControl {
  status: typeof registrations[number];
  audience?: string;
  owner?: string;
}

export interface OrchCompute {
  status: typeof phases[number];
  update?: typeof updates[number];
  issue?: string;
  version?: string;
  localPlatform?: string;
  packageConfigured?: boolean;
  canUpdate: boolean;
  herdr: boolean;
}

export interface OrchSnapshot extends OrchControl {
  baseUrl: string;
  compute?: OrchCompute;
  otter?: OtterComputeFleet;
}

export type OrchCommand = OrchAction | OtterComputeCommand;

export type OrchAction =
  | { kind: "connect"; audience: string }
  | { kind: "compute-enable"; projectsRoot: string; herdrConfig?: string }
  | { kind: "compute-update" | "compute-disable" | "disconnect" };

export function orchOrigin(value: string): string | undefined {
  const input = value.trim();
  if (input.length > 1024 || !/^https:\/\/[^/?#@\\\s%]+\/?$/i.test(input)) return;
  try {
    const url = new URL(input);
    if (!url.hostname || url.port === "0" || url.hostname === "localhost") return;
    // The daemon still enforces its outbound policy, including all DNS resolutions.
    if ((/^\d+(?:\.\d+){3}$/.test(url.hostname) && /^(?:0|10|127|169\.254|172\.(?:1[6-9]|2\d|3[01])|192\.168)\./.test(url.hostname))
        || /^\[(?:::|f[cd]|fe[89ab])/i.test(url.hostname)) return;
    return url.origin;
  } catch {
    return;
  }
}

export function orchIssue(code: unknown): string | undefined {
  switch (code) {
    case "orch_projects_invalid": return "projects";
    case "orch_otter_device_denied": case "orch_otter_machine_conflict": case "orch_otter_machine_unknown": return "otterDevice";
    case "orch_otter_credential_invalid": case "orch_otter_pair_invalid": case "orch_otter_session_invalid":
    case "orch_otter_tunnel_closed": case "orch_otter_not_ready": return "otterRelay";
    case "orch_otter_busy": case "orch_otter_tunnel_busy": case "orch_otter_backpressure": return "busy";
    case "orch_herdr_not_ready": return "herdrStartup";
    case "orch_node_credentials_failed": case "orch_node_identity_invalid": return "identity";
    case "orch_node_exited": case "orch_welcome_timeout": return "startup";
    case "orch_herdr_config_invalid": case "orch_herdr_config_changed":
    case "orch_herdr_snapshot_failed": case "orch_herdr_unsupported": return "herdr";
    case "orch_package_unconfigured": case "orch_package_key_missing": case "orch_package_origin_missing":
    case "orch_package_origin_invalid": return "source";
    case "orch_package_invalid": case "orch_package_signature_invalid": case "orch_package_digest_invalid":
    case "orch_package_rollback": return "verification";
    case "orch_download_failed": return "download";
    case "orch_uplink_audience_invalid": return "audience";
    case "orch_uplink_connect_denied": case "orch_uplink_revoked_or_denied": case "orch_pair_forbidden": return "denied";
    case "orch_uplink_connect_conflict": case "orch_pair_conflict": return "conflict";
    case "orch_control_offline": case "orch_compute_inactive": return "offline";
    case "orch_tasks_active": case "orch_compute_busy": case "orch_uplink_busy": return "busy";
    case "naccount_signed_out": return "signedOut";
  }
}

function oneOf<T extends string>(value: unknown, options: readonly T[]): T {
  const found = options.find(option => option === value);
  if (!found) throw new Error("Invalid Orch status");
  return found;
}

export function orchObject(input: unknown): Record<string, unknown> {
  if (input && typeof input === "object" && !Array.isArray(input)) return input as Record<string, unknown>;
  throw new Error("Invalid Orch response");
}

export function orchControl(input: unknown): OrchControl {
  const data = orchObject(input);
  const status = oneOf(data.status, registrations);
  if (data.signedIn !== (status !== "signed_out") || data.canExecute !== (status === "connected")) {
    throw new Error("Invalid Orch authorization");
  }
  if (status === "signed_out" || status === "unregistered") return { status };
  const { loomId, workspace, bindingVersion, enrollmentGeneration } = data;
  const audience = typeof data.audience === "string" && orchOrigin(data.audience);
  if (!audience || typeof loomId !== "string" || !/^loom-[a-f0-9]{64}$/.test(loomId)
      || typeof workspace !== "string" || !/^[a-f0-9]{64}$/.test(workspace)
      || ![bindingVersion, enrollmentGeneration].every(v => typeof v === "number" && Number.isSafeInteger(v) && v > 0)
      || (status === "connected" && (data.wsConnected !== true || data.haltedReason != null))) {
    throw new Error("Invalid Orch registration");
  }
  return { status, audience, owner: JSON.stringify([loomId, audience, workspace, bindingVersion, enrollmentGeneration]) };
}

export function orchCompute(input: unknown): OrchCompute {
  const data = orchObject(input);
  const status = oneOf(data.status, phases);
  const update = data.updateStatus === undefined ? undefined : oneOf(data.updateStatus, updates);
  const { version, packageConfigured, localPlatform } = data;
  return {
    status, update, canUpdate: data.canUpdate === true, herdr: data.herdr === true,
    issue: orchIssue(status === "failed" ? data.code : data.updateError),
    version: typeof version === "string" && /^\d{1,9}\.\d{1,9}\.\d{1,9}$/.test(version) ? version : undefined,
    localPlatform: typeof localPlatform === "string" && /^[a-z0-9_]+-[a-z0-9_]+$/.test(localPlatform) ? localPlatform : undefined,
    packageConfigured: typeof packageConfigured === "boolean" ? packageConfigured : undefined,
  };
}

export function orchPackageIssue(compute: OrchCompute): string | undefined {
  if (compute.packageConfigured === undefined || !compute.localPlatform) return "legacy";
  if (!platform.test(compute.localPlatform)) return "platform";
  if (!compute.packageConfigured) return "source";
}

export function orchUpdating(compute: OrchCompute): boolean {
  // A failed recovery can retain its last update phase after the worker exits.
  return compute.status !== "failed" && !!compute.update && ["checking", "draining", "switching", "recovering"].includes(compute.update);
}

export function orchAllowed(view: OrchSnapshot, kind: OrchAction["kind"]): boolean {
  const c = view.compute;
  if (c?.status === "stopping") return false;
  if (kind === "connect") return view.status === "unregistered" || view.status === "enrolled" || view.status === "halted";
  if (!view.owner || !c) return false;
  if (kind === "disconnect") return true;
  if (kind === "compute-disable") return c.status !== "disabled";
  if (view.status !== "connected" || orchPackageIssue(c) || orchUpdating(c)) return false;
  if (kind === "compute-update") return c.status === "connected" && c.canUpdate;
  return kind === "compute-enable" && ["disabled", "failed", "prepared", "offline"].includes(c.status);
}

export function orchPathIssue(localPlatform: string, projects: string, herdr: string): string | undefined {
  const windows = localPlatform.startsWith("windows-");
  const normalize = (value: string) => windows ? value.replaceAll("\\", "/").toLowerCase() : value;
  const root = normalize(projects.trim()).replace(/\/$/, "");
  const config = normalize(herdr.trim());
  function valid(path: string) {
    const absolute = windows ? /^c:\/[^/]/.test(path) && !/[:*?"<>|]/.test(path.slice(2)) : /^\/[^/]/.test(path);
    return absolute && !/[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/.test(path) && !path.split("/").some(part => part === ".." || part === ".");
  }
  if (!valid(root)) return "projects";
  if (config && (!windows || !valid(config) || config.endsWith("/") || config === root || config.startsWith(`${root}/`))) return "herdr";
}
