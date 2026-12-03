// Manages local + NAccount cloud hosted third-party accounts, filtering, promotion sync, and edit dialogs.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { uiFormat, uiText } from "../../i18n/index.ts";
import { pushAppToast } from "../feedback/AppFeedback";
import {
  deleteHostedAccount,
  hostedAccountError,
  type HostedAccountSummary,
  type HostedAccountUpsertPayload,
  listHostedAccounts,
  revealHostedAccount,
  syncHostedAccounts,
  upsertHostedAccount,
} from "../../services/hostedAccounts";

export type HostedVaultFilter = "all" | "cloud" | "local";

export function useHostedAccountsController(
  baseUrl: string,
  online: boolean,
  signedIn: boolean,
  refreshTick = 0,
) {
  const [accounts, setAccounts] = useState<HostedAccountSummary[]>([]);
  const [cloudWarning, setCloudWarning] = useState<string | null>(null);
  const [filter, setFilter] = useState<HostedVaultFilter>("all");
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [syncingId, setSyncingId] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editingEntry, setEditingEntry] = useState<HostedAccountSummary | null>(null);
  const [editingSecrets, setEditingSecrets] = useState<Record<string, string> | null>(null);
  const generation = useRef(0);
  // A refresh only supersedes other list reads. Unmount also invalidates all mutation/reveal replies.
  const owner = useRef(0);
  useLayoutEffect(() => () => { owner.current += 1; }, []);

  const reload = useCallback(async () => {
    const token = ++generation.current;
    if (!online) {
      setAccounts([]);
      setCloudWarning(null);
      setBusy(false);
      return;
    }
    setBusy(true);
    setError("");
    try {
      const response = await listHostedAccounts(baseUrl);
      if (generation.current !== token) return;
      setAccounts(signedIn ? response.accounts : response.accounts.filter(a => a.source === "local"));
      setCloudWarning(response.cloudWarning ?? null);
    } catch (failure) {
      if (generation.current === token) {
        setError(hostedAccountError(failure));
      }
    } finally {
      if (generation.current === token) {
        setBusy(false);
      }
    }
  }, [baseUrl, online, signedIn]);

  useEffect(() => {
    void reload();
    return () => {
      generation.current += 1;
    };
  }, [reload, refreshTick]);

  const counts = useMemo(() => {
    let cloud = 0;
    let local = 0;
    for (const item of accounts) {
      if (item.source === "cloud") cloud += 1;
      else local += 1;
    }
    return { all: accounts.length, cloud, local };
  }, [accounts]);

  useEffect(() => {
    if ((!signedIn || counts.cloud === 0 || counts.local === 0) && filter !== "all") {
      setFilter("all");
    }
  }, [counts.cloud, counts.local, filter, signedIn]);

  const filteredAccounts = useMemo(() => {
    const normalizedQuery = query.trim().toLowerCase();
    return accounts.filter((item) => {
      if (signedIn && filter === "cloud" && item.source !== "cloud") return false;
      if (signedIn && filter === "local" && item.source !== "local") return false;
      if (!normalizedQuery) return true;
      return (
        item.platform.toLowerCase().includes(normalizedQuery) ||
        item.platformName.toLowerCase().includes(normalizedQuery) ||
        item.label.toLowerCase().includes(normalizedQuery) ||
        item.accountHint.toLowerCase().includes(normalizedQuery)
      );
    });
  }, [accounts, filter, query, signedIn]);

  const openCreateDialog = () => {
    setError("");
    setEditingEntry(null);
    setEditingSecrets(null);
    setDialogOpen(true);
  };

  const openEditDialog = async (entry: HostedAccountSummary) => {
    if (busy || (entry.source === "cloud" && !signedIn)) return;
    const token = owner.current;
    setBusy(true);
    setError("");
    try {
      const revealed = await revealHostedAccount(baseUrl, entry.id, entry.source);
      if (owner.current !== token) return;
      setEditingEntry(revealed.account);
      setEditingSecrets(revealed.secrets);
      setDialogOpen(true);
    } catch (failure) {
      if (owner.current === token) setError(hostedAccountError(failure));
    } finally {
      if (owner.current === token) setBusy(false);
    }
  };

  const closeDialog = () => {
    setDialogOpen(false);
    setEditingEntry(null);
    setEditingSecrets(null);
  };

  const saveEntry = async (payload: HostedAccountUpsertPayload): Promise<boolean> => {
    const token = owner.current;
    setBusy(true);
    setError("");
    try {
      const { account } = await upsertHostedAccount(baseUrl, payload);
      if (owner.current !== token) return false;
      setAccounts((prev) => {
        const rest = prev.filter((item) => !(item.id === account.id && item.source === account.source));
        return [account, ...rest];
      });
      pushAppToast({
        level: "info",
        text: uiFormat("account.vault.toastSaved", { label: account.label }),
      });
      closeDialog();
      return true;
    } catch (failure) {
      if (owner.current === token) setError(hostedAccountError(failure));
      return false;
    } finally {
      if (owner.current === token) setBusy(false);
    }
  };

  const deleteEntry = async (entry: HostedAccountSummary) => {
    if (busy) return;
    const token = owner.current;
    setBusy(true);
    setError("");
    try {
      await deleteHostedAccount(baseUrl, entry.id, entry.source);
      if (owner.current !== token) return;
      setAccounts((prev) => prev.filter((item) => !(item.id === entry.id && item.source === entry.source)));
      pushAppToast({ level: "info", text: uiText("account.vault.toastDeleted") });
    } catch (failure) {
      if (owner.current === token) setError(hostedAccountError(failure));
    } finally {
      if (owner.current === token) setBusy(false);
    }
  };

  const sync = async (target: { id: string } | { all: true }) => {
    if (!signedIn || syncingId) return;
    const token = owner.current;
    setSyncingId("id" in target ? target.id : "__all__");
    setError("");
    try {
      const response = await syncHostedAccounts(baseUrl, target);
      if (owner.current !== token) return;
      setAccounts(response.accounts);
      setCloudWarning(response.cloudWarning ?? null);
      pushAppToast({
        level: "info",
        text: uiFormat("account.vault.toastSynced", { count: response.syncedIds.length }),
      });
    } catch (failure) {
      if (owner.current === token) setError(hostedAccountError(failure));
    } finally {
      if (owner.current === token) setSyncingId(null);
    }
  };

  const syncEntry = (entry: HostedAccountSummary) => entry.source === "local" && sync({ id: entry.id });
  const syncAllLocal = () => counts.local > 0 && sync({ all: true });

  return {
    accounts,
    filteredAccounts,
    counts,
    filter,
    setFilter,
    query,
    setQuery,
    cloudWarning,
    busy,
    syncingId,
    error,
    dialogOpen,
    editingEntry,
    editingSecrets,
    reload,
    openCreateDialog,
    openEditDialog,
    closeDialog,
    saveEntry,
    deleteEntry,
    syncEntry,
    syncAllLocal,
  };
}
