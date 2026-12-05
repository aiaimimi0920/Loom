import { useEffect, useRef, useState } from "react";
import { Button, CopyButton, Input, Notice, Stack } from "@neuro/ui";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useUiText } from "../../i18n/index.ts";
import { accountError, accountRequest, type AccountView } from "../../services/accountLogin";
import { SettingsSectionIcon } from "./settingsModel";

export function AccountSettingsPanel({ baseUrl, online = true }: { baseUrl: string; online?: boolean }) {
  const { t, tf } = useUiText();
  const [view, setView] = useState<AccountView>({ status: "signed_out" });
  const [origin, setOrigin] = useState("");
  const [deviceName, setDeviceName] = useState(() => t("settings.cloud.account.defaultDeviceName"));
  const [busy, setBusy] = useState(online);
  const [error, setError] = useState("");
  const generation = useRef(0);

  useEffect(() => {
    const token = ++generation.current;
    if (!online) {
      setBusy(false);
      setError("");
      setView({ status: "signed_out" });
      return () => { generation.current++; };
    }
    setBusy(true);
    void accountRequest(baseUrl, "status").then(async (result) => {
      if (generation.current !== token) return;
      setView(result);
      if (result.status === "signed_in") {
        const refreshed = await accountRequest(baseUrl, "refresh");
        if (generation.current === token) setView(refreshed);
      }
    }).catch((failure: unknown) => {
      if (generation.current === token) setError(accountError(failure));
    }).finally(() => { if (generation.current === token) setBusy(false); });
    return () => { generation.current++; };
  }, [baseUrl, online]);

  async function perform(action: "start" | "poll" | "refresh" | "logout", body: unknown = {}) {
    const token = ++generation.current;
    setBusy(true);
    setError("");
    try {
      const result = await accountRequest(baseUrl, action, body);
      if (generation.current === token) setView(result);
    } catch (failure) {
      if (generation.current === token) {
        setError(accountError(failure));
        if (failure instanceof Error && failure.message.includes("account_signed_out")) setView({ status: "signed_out" });
      }
    } finally {
      if (generation.current === token) setBusy(false);
    }
  }

  useEffect(() => {
    if (busy || view.status !== "pending") return;
    const timer = window.setTimeout(() => { void perform("poll", { requestId: view.requestId }); }, 5_000);
    return () => window.clearTimeout(timer);
  }, [busy, view, baseUrl]);

  async function openAuthorization() {
    if (view.status !== "pending") return;
    try {
      if (isTauri()) await invoke("open_loom_account_login", { baseUrl, requestId: view.requestId });
      else window.open(view.authorizationUrl, "_blank", "noopener,noreferrer");
    } catch { setError(t("settings.cloud.account.openBrowserFailed")); }
  }

  return (
    <section className="settings-general-panel settings-account-panel" data-setting-id="loom-account" tabIndex={-1} aria-label={t("settings.cloud.account.panelAria")}>
      <header className="settings-general-panel__header settings-group-band">
        <span className="settings-group-band__title">
          <SettingsSectionIcon kind="account" />
          <strong>{t("settings.cloud.account.header")}</strong>
        </span>
      </header>
      {view.status === "signed_out" && <>
        <div className="settings-network-row">
          <div className="settings-network-row__label"><strong>{t("settings.cloud.account.originLabel")}</strong></div>
          <Input className="settings-network-row__control" aria-label={t("settings.cloud.account.originLabel")} value={origin} onChange={(event) => setOrigin(event.target.value)} placeholder={t("settings.cloud.account.originPlaceholder")} disabled={busy} />
        </div>
        <div className="settings-network-row">
          <div className="settings-network-row__label"><strong>{t("settings.cloud.account.deviceNameLabel")}</strong></div>
          <div className="settings-account-inline-control">
            <Input aria-label={t("settings.cloud.account.deviceNameLabel")} value={deviceName} maxLength={80} onChange={(event) => setDeviceName(event.target.value)} disabled={busy} />
            <Button compact variant="primary" loading={busy} disabled={busy || !origin.trim() || !deviceName.trim()} onClick={() => void perform("start", { origin, deviceName })}>{t("settings.cloud.account.signIn")}</Button>
          </div>
        </div>
        {view.remoteRevoked === false && <Notice tone="warning">{t("settings.cloud.account.remoteRevokePending")}</Notice>}
      </>}
      {view.status === "pending" && (
        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{t("settings.cloud.account.pendingPrompt")}<code>{view.fingerprint}</code></strong>
            <span>{tf("settings.cloud.account.serviceOrigin", { origin: view.origin })}</span>
          </div>
          <Stack horizontal className="settings-general-toggle">
            <Button compact variant="primary" onClick={() => void openAuthorization()}>{t("settings.cloud.account.continueInBrowser")}</Button>
            <CopyButton compact label={t("settings.cloud.account.copyLoginUrl")} copiedLabel={t("common.copied")} errorLabel={t("settings.cloud.account.copyLoginUrlFailed")} onCopy={() => navigator.clipboard.writeText(view.authorizationUrl)}>{t("settings.cloud.account.copyLoginUrl")}</CopyButton>
            <Button compact loading={busy} disabled={busy} onClick={() => void perform("logout")}>{t("settings.cloud.account.cancelSignIn")}</Button>
          </Stack>
        </div>
      )}
      {view.status === "signed_in" && (
        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{tf("settings.cloud.account.signedInAs", { user: view.session.username || view.session.accountId })} · {view.session.deviceName}</strong>
            <span><code>{view.origin}</code></span>
          </div>
          <Stack horizontal className="settings-general-toggle">
            <Button compact loading={busy} disabled={busy} onClick={() => void perform("refresh")}>{t("settings.cloud.account.checkStatus")}</Button>
            <Button compact disabled={busy} onClick={() => void perform("logout")}>{t("settings.cloud.account.signOut")}</Button>
          </Stack>
        </div>
      )}
      {error && <Notice tone="danger">{error}</Notice>}
    </section>
  );
}
