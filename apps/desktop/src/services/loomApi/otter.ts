// Otter bridge, device, and canvas workflow daemon clients.
import { DEFAULT_LOOM_DAEMON_URL } from "./defaults.ts";
import type { LoomWorkflowMetadata } from "./coreTypes.ts";
import type {
  OtterWorkflowInstantiateResponse,
  LoomDeviceKind,
  LoomDevicesResponse,
  LoomManagedDevice,
  LoomOtterBridgeStatus,
} from "./otterTypes.ts";
import { deleteJson, getJson, postJson, putJson } from "./transport.ts";

export async function startOtterBridge(
  baseUrl = DEFAULT_LOOM_DAEMON_URL,
  port?: number,
): Promise<LoomOtterBridgeStatus> {
  const body = typeof port === "number" ? { port } : {};
  return await postJson<LoomOtterBridgeStatus>(baseUrl, "/v1/hook-bridge/start", body);
}

export async function getOtterBridgeStatus(
  baseUrl = DEFAULT_LOOM_DAEMON_URL,
): Promise<LoomOtterBridgeStatus> {
  return await getJson<LoomOtterBridgeStatus>(baseUrl, "/v1/hook-bridge/status");
}

export async function listManagedDevices(
  baseUrl = DEFAULT_LOOM_DAEMON_URL,
): Promise<LoomDevicesResponse> {
  return await getJson<LoomDevicesResponse>(baseUrl, "/v1/devices");
}

// Transport and host labels don't identify an Otter control target.
export function pairedOtterSettingsDevices(devices: readonly LoomManagedDevice[]): LoomManagedDevice[] {
  const byId = new Map<string, LoomManagedDevice>();
  for (const device of devices) {
    if (device.isLocal || device.approval !== "approved" || device.enabled !== true ||
        typeof device.publicKey !== "string" || !device.publicKey ||
        typeof device.id !== "string" || !/^[a-zA-Z0-9_-]{1,64}$/.test(device.id)) continue;
    byId.set(device.id, device);
  }
  return [...byId.values()];
}

export async function approveManagedDevice(
  baseUrl: string,
  deviceId: string,
): Promise<LoomDevicesResponse> {
  return await postJson<LoomDevicesResponse>(
    baseUrl,
    `/v1/devices/${encodeURIComponent(deviceId)}/approve`,
    {},
  );
}

export async function updateManagedDevice(
  baseUrl: string,
  deviceId: string,
  input: { name: string; kind: LoomDeviceKind; address: string; enabled: boolean },
): Promise<LoomDevicesResponse> {
  return await putJson<LoomDevicesResponse>(
    baseUrl,
    `/v1/devices/${encodeURIComponent(deviceId)}`,
    input,
  );
}

export async function removeManagedDevice(
  baseUrl: string,
  deviceId: string,
): Promise<LoomDevicesResponse> {
  return await deleteJson<LoomDevicesResponse>(
    baseUrl,
    `/v1/devices/${encodeURIComponent(deviceId)}`,
  );
}

export async function instantiateOtterWorkflow(
  baseUrl: string,
  request: {
    nodes: unknown[];
    edges: unknown[];
    mode?: string;
    workflowId?: string | null;
  },
): Promise<OtterWorkflowInstantiateResponse> {
  return await postJson<OtterWorkflowInstantiateResponse>(
    baseUrl,
    "/v1/hook-bridge/workflows/instantiate",
    request,
  );
}

export async function updateOtterWorkflowNode(
  baseUrl: string,
  request: {
    workflowId: string;
    nodeId: string;
    param: string;
    value: unknown;
  },
): Promise<Record<string, unknown>> {
  return await postJson<Record<string, unknown>>(
    baseUrl,
    "/v1/hook-bridge/workflows/nodes/update",
    request,
  );
}

export async function saveWorkflowBundle(
  baseUrl: string,
  workflow: Pick<LoomWorkflowMetadata, "id">,
  data: string,
): Promise<void> {
  await putJson(baseUrl, `/v1/workflows/${encodeURIComponent(workflow.id)}`, { data });
}

export async function saveOtterCanvasWorkflow(
  baseUrl: string,
  request: {
    workflowId: string;
    selectedNodeId: string;
    workflowName?: string;
    target?: string;
  },
): Promise<void> {
  const trimmedTarget = request.target?.trim();
  await putJson(
    baseUrl,
    `/v1/hook-bridge/canvas/workflows/${encodeURIComponent(request.workflowId)}`,
    {
      selectedNodeId: request.selectedNodeId,
      workflowName: request.workflowName ?? request.workflowId,
      ...(trimmedTarget ? { target: trimmedTarget } : {}),
    },
  );
}
