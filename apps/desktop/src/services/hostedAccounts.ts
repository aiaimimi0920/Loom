// Client API bindings for Loom local + NAccount cloud hosted third-party accounts.
import { uiText } from "../i18n/index.ts";
import { postJson } from "./loomApi/transport.ts";

export type HostedAccountSource = "local" | "cloud";
export type HostedAuthMode = "password" | "api_key" | "cookie" | "preset";
export type HostedAiPolicy = "allow" | "confirm" | "deny";

export interface HostedAccountSummary {
  id: string;
  source: HostedAccountSource;
  platform: string;
  platformName: string;
  label: string;
  accountHint: string;
  authMode: HostedAuthMode;
  aiPolicy: HostedAiPolicy;
  endpointUrl: string;
  createdAt: number;
  updatedAt: number;
  pendingAiRequest?: boolean;
}

export interface HostedAccountsListResponse {
  accounts: HostedAccountSummary[];
  cloudSignedIn: boolean;
  cloudWarning?: string | null;
}

export interface HostedAccountUpsertPayload {
  id?: string;
  source: HostedAccountSource;
  platform: string;
  platformName: string;
  label: string;
  accountHint?: string;
  authMode: HostedAuthMode;
  aiPolicy: HostedAiPolicy;
  endpointUrl?: string;
  secrets?: Record<string, string>;
}

export interface HostedAccountRevealed {
  account: HostedAccountSummary;
  secrets: Record<string, string>;
}

export interface HostedAccountsSyncResponse extends HostedAccountsListResponse {
  syncedIds: string[];
}

export async function listHostedAccounts(baseUrl: string): Promise<HostedAccountsListResponse> {
  return postJson<HostedAccountsListResponse>(baseUrl, "/v1/hosted-accounts/list", {});
}

export async function upsertHostedAccount(
  baseUrl: string,
  payload: HostedAccountUpsertPayload,
): Promise<{ account: HostedAccountSummary }> {
  return postJson<{ account: HostedAccountSummary }>(baseUrl, "/v1/hosted-accounts/upsert", payload);
}

export async function revealHostedAccount(
  baseUrl: string,
  id: string,
  source: HostedAccountSource,
): Promise<HostedAccountRevealed> {
  return postJson<HostedAccountRevealed>(baseUrl, "/v1/hosted-accounts/reveal", { id, source });
}

export async function deleteHostedAccount(
  baseUrl: string,
  id: string,
  source: HostedAccountSource,
): Promise<{ deleted: boolean; id: string }> {
  return postJson<{ deleted: boolean; id: string }>(baseUrl, "/v1/hosted-accounts/delete", { id, source });
}

export async function syncHostedAccounts(
  baseUrl: string,
  target: { id?: string; all?: boolean },
): Promise<HostedAccountsSyncResponse> {
  return postJson<HostedAccountsSyncResponse>(baseUrl, "/v1/hosted-accounts/sync", target);
}

export async function approveHostedAccountAiAccess(
  baseUrl: string,
  id: string,
  approved: boolean,
): Promise<{ id: string; approved: boolean }> {
  return postJson<{ id: string; approved: boolean }>(baseUrl, "/v1/hosted-accounts/approve", { id, approved });
}

const ERROR_KEYS: ReadonlyArray<readonly [string, string]> = [
  ["hosted_account_invalid", "account.vault.error.invalidInput"],
  ["hosted_account_not_found", "account.vault.error.notFound"],
  ["hosted_account_conflict", "account.vault.error.conflict"],
  ["hosted_account_limit_exceeded", "account.vault.error.limitExceeded"],
  ["hosted_account_store_unavailable", "account.vault.error.storeUnavailable"],
  ["naccount_login_required", "account.vault.error.loginRequired"],
  ["naccount_signed_out", "account.vault.error.loginRequired"],
  ["naccount_network_unavailable", "settings.cloud.error.naccountUnavailable"],
];

export function hostedAccountError(error: unknown): string {
  const message = error instanceof Error ? error.message : String(error);
  const found = ERROR_KEYS.find(([code]) => message.includes(code));
  if (found) return uiText(found[1]);
  return uiText("account.vault.error.generic");
}
