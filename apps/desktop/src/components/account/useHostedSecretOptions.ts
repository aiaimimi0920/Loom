// Loads hosted third-party accounts and resolves a chosen secret value on save for MCP and Art dialogs.
import { useCallback, useEffect, useRef, useState } from "react";
import { uiText } from "../../i18n/index.ts";
import {
  type HostedAccountSummary,
  listHostedAccounts,
  revealHostedAccount,
} from "../../services/hostedAccounts";

const SECRET_PRIORITY_KEYS = [
  "token",
  "botToken",
  "appSecret",
  "secretAccessKey",
  "password",
  "cookie",
  "totpSecret",
] as const;

export function pickPrimaryHostedSecret(
  secrets: Record<string, string>,
  preferredKey?: string,
): string {
  const entries = Object.entries(secrets).filter(([, val]) => Boolean(val && val.trim()));
  if (entries.length === 0) return "";
  if (preferredKey) {
    const normalized = preferredKey.toLowerCase().replace(/[^a-z0-9]/g, "");
    const exact = entries.find(
      ([key]) => key.toLowerCase().replace(/[^a-z0-9]/g, "") === normalized,
    );
    if (exact) return exact[1];
  }
  for (const candidate of SECRET_PRIORITY_KEYS) {
    const value = secrets[candidate];
    if (value && value.trim()) return value;
  }
  return entries[0][1];
}

export function formatHostedAccountOptionLabel(entry: HostedAccountSummary): string {
  const hasCustomLabel =
    Boolean(entry.label) && entry.label.toLowerCase() !== entry.platformName.toLowerCase();
  const base = hasCustomLabel ? `${entry.platformName} · ${entry.label}` : entry.platformName;
  return entry.accountHint ? `${base} (${entry.accountHint})` : base;
}

export function useHostedSecretOptions(baseUrl: string, active: boolean) {
  const [hostedAccounts, setHostedAccounts] = useState<HostedAccountSummary[]>([]);
  const generation = useRef(0);

  useEffect(() => {
    const token = ++generation.current;
    if (!active || !baseUrl) {
      setHostedAccounts([]);
      return;
    }
    void listHostedAccounts(baseUrl)
      .then((res) => {
        if (generation.current === token) {
          setHostedAccounts(res.accounts);
        }
      })
      .catch(() => {
        if (generation.current === token) {
          setHostedAccounts([]);
        }
      });
    return () => {
      generation.current += 1;
    };
  }, [active, baseUrl]);

  const resolveHostedSecret = useCallback(
    async (compositeKey: string, preferredKey?: string): Promise<string> => {
      const separator = compositeKey.indexOf(":");
      const source = separator > 0 ? compositeKey.slice(0, separator) : "local";
      const id = separator > 0 ? compositeKey.slice(separator + 1) : compositeKey;
      const entry = hostedAccounts.find(
        (item) => item.id === id && (separator <= 0 || item.source === source),
      );
      const resolvedSource = entry?.source ?? (source === "cloud" ? "cloud" : "local");
      const revealed = await revealHostedAccount(baseUrl, id, resolvedSource);
      const secret = pickPrimaryHostedSecret(revealed.secrets, preferredKey);
      if (!secret) {
        throw new Error(uiText("account.vault.error.notFound"));
      }
      return secret;
    },
    [baseUrl, hostedAccounts],
  );

  return {
    hostedAccounts,
    resolveHostedSecret,
  };
}
