// The bundled daemon owns enrollment, signing, downloads and the executor's lifetime.
import { getLoomConnectionProfile, isDesktopTauriShell } from "../loomRuntimeTarget.ts";
import { getJson, postJson } from "./transport.ts";
import { otterBatchAllowed, otterConfirmed, readOtterFleet, type OtterComputeCommand } from "./orchOtter.ts";
import {
  orchAllowed, orchCompute, orchControl, orchIssue, orchObject, orchOrigin, orchPathIssue,
  type OrchAction, type OrchCommand, type OrchSnapshot,
} from "./orchStatus.ts";

const route = "/v1/orch-uplink/";

export class OrchRequestError extends Error {}

export function orchFailure(error: unknown, fallback: "read" | "unconfirmed"): string {
  if (error instanceof OrchRequestError) return error.message;
  // Never put IPC/HTTP details, paths or tokens in a notice, even for a malformed reply.
  const code = error instanceof Error ? error.message.match(/(?:^|[:\uFF1A]\s*)([a-z_]{1,80})$/)?.[1] : undefined;
  return orchIssue(code) ?? fallback;
}

export function localOrchTarget(baseUrl: string): boolean {
  const match = /^http:\/\/(?:127\.0\.0\.1|localhost|\[::1\]):([1-9]\d{0,4})\/?$/.exec(baseUrl);
  return !!match && Number(match[1]) <= 65535 && isDesktopTauriShell();
}

async function requireLocal(baseUrl: string, signal: AbortSignal) {
  signal.throwIfAborted();
  if (!localOrchTarget(baseUrl)) throw new OrchRequestError("localOnly");
  const profile = await getLoomConnectionProfile();
  signal.throwIfAborted();
  if (profile.mode !== "local" || !localOrchTarget(profile.activeUrl)
      || profile.activeUrl.replace(/\/$/, "") !== baseUrl.replace(/\/$/, "")) {
    throw new OrchRequestError("localOnly");
  }
}

export async function readOrch(baseUrl: string, signal: AbortSignal): Promise<OrchSnapshot> {
  await requireLocal(baseUrl, signal);
  const control = orchControl(await getJson(baseUrl, `${route}status`, signal));
  if (!control.owner) return { baseUrl, ...control };
  const compute = orchCompute(await getJson(baseUrl, `${route}compute-status`, signal));
  const view: OrchSnapshot = { baseUrl, ...control, compute };
  try {
    view.otter = readOtterFleet(await getJson(baseUrl, `${route}otter-compute`, signal));
  } catch {
    // Older daemons may only support the local executor. Report unavailable, never an empty fleet.
    signal.throwIfAborted();
  }
  return view;
}

function requestBody(view: OrchSnapshot, action: OrchAction) {
  if (!orchAllowed(view, action.kind)) throw new OrchRequestError("changed");
  switch (action.kind) {
    case "connect": {
      const audience = orchOrigin(action.audience);
      if (!audience || (view.audience && view.audience !== audience)) throw new OrchRequestError("audience");
      return { audience };
    }
    case "compute-enable": {
      const projectsRoot = action.projectsRoot.trim();
      const herdrConfig = action.herdrConfig?.trim();
      const issue = orchPathIssue(view.compute?.localPlatform ?? "", projectsRoot, herdrConfig ?? "");
      if (issue) throw new OrchRequestError(issue);
      return herdrConfig ? { projectsRoot, herdrConfig } : { projectsRoot };
    }
    default: return {};
  }
}

const receipts = {
  connect: ["enrolled", "connected"],
  "compute-enable": ["preparing"],
  "compute-update": ["checking"],
  "compute-disable": ["stopping", "disabled"],
  disconnect: ["unregistered", "signed_out"],
};

async function submitOtter(baseUrl: string, expected: OrchSnapshot, command: OtterComputeCommand, signal: AbortSignal) {
  const { action } = command;
  const deviceIds = [...command.deviceIds];
  const batch = { kind: "otter-compute", action, deviceIds } as const;
  if (!otterBatchAllowed(expected, batch)) throw new OrchRequestError("changed");
  const path = `${route}otter-compute`;
  await requireLocal(baseUrl, signal);
  const otter = readOtterFleet(await getJson(baseUrl, path, signal));
  const control = orchControl(await getJson(baseUrl, `${route}status`, signal));
  if (control.owner !== expected.owner || control.status !== expected.status
      || !otterBatchAllowed({ baseUrl, ...control, otter }, batch, expected)) throw new OrchRequestError("changed");
  await requireLocal(baseUrl, signal);
  const reply = readOtterFleet(await postJson(baseUrl, path, { action, deviceIds }, signal));
  if (!otterConfirmed(reply, batch)) throw new OrchRequestError("unconfirmed");
}

export async function submitOrch(baseUrl: string, expected: OrchSnapshot, action: OrchCommand, signal: AbortSignal) {
  if (baseUrl !== expected.baseUrl) throw new OrchRequestError("changed");
  if (action.kind === "otter-compute") return submitOtter(baseUrl, expected, action, signal);
  const body = requestBody(expected, action);
  const kind = action.kind;
  await requireLocal(baseUrl, signal);
  // Recheck the registration last, after confirmation and the compute read. Never
  // forward a projectsRoot to a different principal, workspace or enrollment.
  const compute = expected.owner ? orchCompute(await getJson(baseUrl, `${route}compute-status`, signal)) : undefined;
  const control = orchControl(await getJson(baseUrl, `${route}status`, signal));
  if (control.owner !== expected.owner || control.status !== expected.status
      || compute?.localPlatform !== expected.compute?.localPlatform || compute?.status !== expected.compute?.status
      || !orchAllowed({ baseUrl, ...control, compute }, kind)) throw new OrchRequestError("changed");
  await requireLocal(baseUrl, signal);
  signal.throwIfAborted();
  const reply = orchObject(await postJson(baseUrl, route + kind, body, signal));
  if (typeof reply.status !== "string" || !receipts[kind].includes(reply.status)) throw new OrchRequestError("unconfirmed");
  // These are only acknowledgements. The UI always reads back both real states.
}
