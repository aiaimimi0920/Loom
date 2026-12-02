// Coordinates NAccount unified identity session, browser OAuth PKCE polling, and local sign-out.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { uiText } from "../../i18n/index.ts";
import { cloudError, naccountRequest, type NAccountView } from "../../services/naccount";

const DEFAULT_ACCOUNT_CENTER_URL = "https://naccount-auth.aiaimimi.com/account";

export function useUnifiedAccountSession(baseUrl: string, online: boolean) {
  const [session, setSession] = useState<{ owner: string; view: NAccountView } | null>(null);
  const naccountView = online && session?.owner === baseUrl ? session.view : null;
  const setNAccountView = useCallback((view: NAccountView | null) => {
    setSession(view ? { owner: baseUrl, view } : null);
  }, [baseUrl]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const generation = useRef(0);

  const hydrate = useCallback(async () => {
    const token = ++generation.current;
    if (!online) {
      setBusy(false);
      setError("");
      setNAccountView(null);
      return;
    }
    setBusy(true);
    setError("");
    try {
      const current = await naccountRequest(baseUrl, "status");
      if (generation.current !== token) return;
      if (current.status === "signed_in") {
        setSession(old => old?.owner === baseUrl && old.view.status === "signed_in" &&
          old.view.principal === current.principal ? old : null);
      }
      const next = current.status === "signed_in" ? await naccountRequest(baseUrl, "refresh") : current;
      if (generation.current === token) {
        setNAccountView(next);
      }
    } catch (failure) {
      if (generation.current === token) {
        setNAccountView(null);
        setError(cloudError(failure));
      }
    } finally {
      if (generation.current === token) {
        setBusy(false);
      }
    }
  }, [baseUrl, online, setNAccountView]);

  useLayoutEffect(() => {
    setNAccountView(null);
    void hydrate();
    return () => {
      generation.current += 1;
    };
  }, [hydrate, setNAccountView]);

  useEffect(() => {
    if (busy || !online || naccountView?.status !== "pending" || error) return;
    const timer = window.setTimeout(() => {
      const token = ++generation.current;
      void naccountRequest(baseUrl, "status")
        .then((next) => {
          if (generation.current === token) {
            setNAccountView(next);
          }
        })
        .catch((failure: unknown) => {
          if (generation.current === token) {
            setError(cloudError(failure));
          }
        });
    }, 2_000);
    return () => window.clearTimeout(timer);
  }, [baseUrl, busy, error, naccountView, online]);

  const launchPendingBrowser = useCallback(
    async (requestId: string, authorizationUrl: string) => {
      try {
        if (isTauri()) {
          await invoke("open_loom_naccount_login", { baseUrl, requestId });
        } else {
          window.open(authorizationUrl, "_blank", "noopener,noreferrer");
        }
      } catch {
        setError(uiText("settings.cloud.account.openBrowserFailed"));
      }
    },
    [baseUrl],
  );

  const startSignIn = async () => {
    if (busy || !online) return;
    const token = ++generation.current;
    setBusy(true);
    setError("");
    try {
      const next = await naccountRequest(baseUrl, "start");
      if (generation.current !== token) return;
      setNAccountView(next);
      if (next.status === "pending") {
        await launchPendingBrowser(next.requestId, next.authorizationUrl);
      }
    } catch (failure) {
      if (generation.current === token) {
        setError(cloudError(failure));
      }
    } finally {
      if (generation.current === token) {
        setBusy(false);
      }
    }
  };

  const openBrowserAuth = async () => {
    if (naccountView?.status !== "pending") return;
    setError("");
    await launchPendingBrowser(naccountView.requestId, naccountView.authorizationUrl);
  };

  const openAccountCenter = async () => {
    const url =
      (naccountView && "accountCenterUrl" in naccountView && naccountView.accountCenterUrl) ||
      DEFAULT_ACCOUNT_CENTER_URL;
    try {
      if (isTauri()) {
        await invoke("open_loom_naccount_center");
      } else {
        window.open(url, "_blank", "noopener,noreferrer");
      }
    } catch {
      setError(uiText("settings.cloud.account.openBrowserFailed"));
    }
  };

  const cancelOrSignOut = async () => {
    if (busy) return;
    const token = ++generation.current;
    setBusy(true);
    setError("");
    try {
      const next = await naccountRequest(baseUrl, "logout");
      if (generation.current === token) {
        setNAccountView(next);
      }
    } catch (failure) {
      if (generation.current === token) {
        setError(cloudError(failure));
      }
    } finally {
      if (generation.current === token) {
        setBusy(false);
      }
    }
  };

  const signedInNAccount = naccountView?.status === "signed_in" ? naccountView : null;
  const signedIn = Boolean(signedInNAccount);
  const principal = signedInNAccount?.principal ?? "";
  const displayName = signedInNAccount ? signedInNAccount.name || signedInNAccount.principal : "";
  const email = signedInNAccount?.email ?? "";
  const avatarUrl = signedInNAccount?.avatarUrl ?? "";
  const avatarInitial = displayName ? Array.from(displayName.trim())[0]?.toUpperCase() ?? "" : "";
  const pendingUrl = naccountView?.status === "pending" ? naccountView.authorizationUrl : null;
  const remoteRevokeWarning =
    naccountView?.status === "signed_out" && naccountView.remoteRevoked === false
      ? uiText("settings.cloud.naccount.remoteRevokeIncomplete")
      : null;
  const canStartSignIn = Boolean(
    online && !busy && (!naccountView || (naccountView.status === "signed_out" && naccountView.configured)),
  );

  return {
    naccountView,
    signedIn,
    principal,
    displayName,
    secondaryLabel: principal,
    email,
    avatarUrl,
    avatarInitial,
    pendingUrl,
    remoteRevokeWarning,
    busy,
    error,
    canStartSignIn,
    refreshSession: hydrate,
    startSignIn,
    openBrowserAuth,
    openAccountCenter,
    cancelOrSignOut,
  };
}
