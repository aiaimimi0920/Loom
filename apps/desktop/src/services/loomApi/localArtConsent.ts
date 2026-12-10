// Native administrator transport; never receives or exposes a Device token or an execution grant.
import { postJson } from "./transport.ts";

type Permission = "local_state" | "preview" | "loom_service" | "workspace_result";
export type LocalArtConsentDecision = "allow" | "allow_until_revoked" | "revoke";

// Wire sentinel; unlike a normal timestamp it is outside JavaScript's Date range.
export const LOCAL_ART_UNTIL_REVOKED_MS = Number.MAX_SAFE_INTEGER;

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
  supportsPermanentApproval?: boolean;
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
  decision: LocalArtConsentDecision,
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
