import { useEffect, useRef, useState } from "react";
import { Button, Notice, Stack } from "@neuro/ui";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useUiText } from "../../i18n/index.ts";
import { cloudError, naccountRequest, type NAccountView } from "../../services/naccount";
import { CloudResourcesPanel } from "./CloudResourcesPanel";
import { CloudDownloadsPanel } from "./CloudDownloadsPanel";
import { SettingsSectionIcon } from "./settingsModel";

export function NAccountSettingsPanel({ baseUrl, online = true }: { baseUrl: string; online?: boolean }) {
  const { t } = useUiText();
  const [view, setView] = useState<NAccountView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const generation = useRef(0);
  useEffect(() => {
    const token = ++generation.current;
    if (!online) {
      setBusy(false); setError(""); setView(null);
      return () => { generation.current++; };
    }
    setBusy(true); setError(""); setView(null);
    void naccountRequest(baseUrl, "status").then(async (next) => {
      if (next.status === "signed_in") next = await naccountRequest(baseUrl, "refresh");
      if (token === generation.current) setView(next);
    }).catch((e: unknown) => { if (token === generation.current) setError(cloudError(e)); })
      .finally(() => { if (token === generation.current) setBusy(false); });
    return () => { generation.current++; };
  }, [baseUrl, online]);
  async function action(name: "start" | "status" | "refresh" | "logout") {
    const token = ++generation.current;
    setBusy(true); setError("");
    try {
      const next = await naccountRequest(baseUrl, name);
      if (token === generation.current) setView(next);
    } catch (e) { if (token === generation.current) setError(cloudError(e)); }
    finally { if (token === generation.current) setBusy(false); }
  }
  useEffect(() => {
    if (view?.status !== "pending" || busy || error) return;
    const timer = window.setTimeout(() => { void action("status"); }, 2000);
    return () => window.clearTimeout(timer);
  }, [view, busy, error, baseUrl]);
  async function openLogin() {
    if (view?.status !== "pending") return;
    try {
      if (isTauri()) await invoke("open_loom_naccount_login", { baseUrl, requestId: view.requestId });
      else window.open(view.authorizationUrl, "_blank", "noopener,noreferrer");
    } catch { setError(t("settings.cloud.naccount.openLoginFailed")); }
  }
  return <section className="settings-general-panel settings-account-panel" data-setting-id="loom-naccount" tabIndex={-1} aria-label="NAccount">
    <header className="settings-general-panel__header settings-group-band">
      <span className="settings-group-band__title">
        <SettingsSectionIcon kind="cloud" />
        <strong>NAccount</strong>
      </span>
      {error && (
        <Button compact variant="quiet" className="settings-panel-header-action" loading={busy} disabled={busy} onClick={() => void action("status")}>
          {t("settings.cloud.naccount.retryConnection")}
        </Button>
      )}
    </header>
    {!view && !error && (
      <div className="settings-network-row">
        <div className="settings-network-row__label"><span>{busy ? t("settings.cloud.naccount.connecting") : t("settings.cloud.naccount.statusUnread")}</span></div>
      </div>
    )}
    {view?.status === "signed_out" && <>
      <div className="settings-network-row">
        <div className="settings-network-row__label">
          <strong>{view.configured ? t("settings.cloud.naccount.signedOut") : t("settings.cloud.naccount.notConfigured")}</strong>
        </div>
        <Button compact className="settings-general-toggle" loading={busy} disabled={busy || !view.configured} onClick={() => void action("start")}>{t("settings.cloud.naccount.signIn")}</Button>
      </div>
      {view.remoteRevoked === false && <Notice tone="warning">{t("settings.cloud.naccount.remoteRevokeIncomplete")}</Notice>}
    </>}
    {view?.status === "pending" && (
      <div className="settings-network-row">
        <div className="settings-network-row__label">
          <strong>{t("settings.cloud.naccount.connecting")}</strong>
        </div>
        <Stack horizontal className="settings-general-toggle">
          <Button compact variant="primary" disabled={busy} onClick={() => void openLogin()}>{t("settings.cloud.naccount.signInInBrowser")}</Button>
          <Button compact loading={busy} disabled={busy} onClick={() => void action("logout")}>{t("settings.cloud.naccount.cancelSignIn")}</Button>
        </Stack>
      </div>
    )}
    {view?.status === "signed_in" && <>
      <div className="settings-network-row">
        <div className="settings-network-row__label"><strong>{view.name || view.principal}</strong></div>
        <Stack horizontal className="settings-general-toggle">
          <Button compact loading={busy} disabled={busy} onClick={() => void action("refresh")}>{t("settings.cloud.naccount.checkStatus")}</Button>
          <Button compact disabled={busy} onClick={() => void action("logout")}>{t("settings.cloud.naccount.signOut")}</Button>
        </Stack>
      </div>
      <CloudResourcesPanel key={`${baseUrl}:${view.principal}`} baseUrl={baseUrl} />
      <CloudDownloadsPanel key={`downloads:${baseUrl}:${view.principal}`} baseUrl={baseUrl} />
    </>}
    {error && <Notice tone="danger">{error}</Notice>}
  </section>;
}
