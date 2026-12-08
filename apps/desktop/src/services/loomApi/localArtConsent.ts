// Native administrator transport; never receives or exposes a Device token or an execution grant.
import { postJson } from "./transport.ts";

type Permission = "local_state" | "preview" | "loom_service" | "workspace_result";

interface LocalArtApproval {
  deviceId: string;
  devicePublicKey?: string;
  validUntilMs: number;
  offlineTtlMs: number;
  permissions: Permission[];
  services: string[];
}

export interface LocalArtConsentPreview {
  revision: number;
  artId: string;
  artVersion: string;
  packageDigest: string;
  approvalDurationMs: number;
  permissions: Permission[];
  services: string[];
  approvals: LocalArtApproval[];
}

export function previewLocalArtConsent(baseUrl: string, artId: string) {
  return postJson<LocalArtConsentPreview>(baseUrl, "/v1/art/local/approvals/preview", { artId });
}

export function changeLocalArtConsent(
  baseUrl: string,
  preview: LocalArtConsentPreview,
  deviceId: string,
  decision: "allow" | "revoke",
  expectedDevicePublicKey?: string,
) {
  const { artId, artVersion, packageDigest, revision } = preview;
  return postJson<{ revision: number }>(baseUrl, "/v1/art/local/approvals/change", {
    artId, artVersion, packageDigest, deviceId, decision, expectedRevision: revision, expectedDevicePublicKey,
  });
}

// Metadata only controls whether to offer inspection; all displayed scope comes from daemon verification.
export function declaresOtterExecution(metadata: unknown): boolean {
  return typeof metadata === "object" && metadata !== null && "otterExecution" in metadata;
}
