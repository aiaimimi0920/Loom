// Streamlined popup dialog for Otter device access policy, connection code, and LAN listener settings.
import { useEffect, useRef, useState } from "react";
import { Button, Dialog, Field, Input, Notice, Select, Switch } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import {
  isLoomLanDirty,
  loadLoomLanSettings,
  loadOtterConnections,
  resolveLoomLanPayload,
  saveLoomLanSettings,
  saveOtterConnectionPolicy,
  type LoomLanDraft,
  type LoomLanView,
  type OtterApprovalPolicy,
  type OtterConnectionPolicyDraft,
  type OtterConnectionsView,
} from "../../services/loomApi/otterConnections.ts";
import { errorMessage } from "../../services/loomApi/transport.ts";
import { pushAppToast } from "../feedback/AppFeedback";
import { LoomLanSettings } from "./LoomLanSettings.tsx";
import "./OtterConnectionSettings.css";

const DEFAULT_LAN_DRAFT: LoomLanDraft = { enabled: false, host: "", port: "8766" };

export function OtterConnectionDialog({
  open,
  onOpenChange,
  baseUrl,
  online,
  resolveReturnFocus,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  baseUrl: string;
  online: boolean;
  resolveReturnFocus?: (target: HTMLElement | null) => HTMLElement | null;
}) {
  const { t } = useUiText();
  const [view, setView] = useState<OtterConnectionsView | null>(null);
  const [draft, setDraft] = useState<OtterConnectionPolicyDraft | null>(null);
  const [password, setPassword] = useState("");
  const [passwordEnabled, setPasswordEnabled] = useState(false);
  const [lanView, setLanView] = useState<LoomLanView | null>(null);
  const [lanDraft, setLanDraft] = useState<LoomLanDraft>(DEFAULT_LAN_DRAFT);
  const [busy, setBusy] = useState(false);
  const [loadFailed, setLoadFailed] = useState(false);
  const epoch = useRef(0);
  const running = useRef(false);
  const nameInput = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const current = ++epoch.current;
    running.current = false;
    setView(null);
    setDraft(null);
    setPassword("");
    setPasswordEnabled(false);
    setLanView(null);
    setLanDraft(DEFAULT_LAN_DRAFT);
    setBusy(false);
    setLoadFailed(false);
    if (!open || !online) return () => void (epoch.current += 1);
    void Promise.all([loadOtterConnections(baseUrl), loadLoomLanSettings(baseUrl)])
      .then(([nextPolicy, nextLan]) => {
        if (current !== epoch.current) return;
        setView(nextPolicy);
        setPasswordEnabled(nextPolicy.loom.passwordRequired);
        setDraft({
          name: nextPolicy.loom.name,
          endpoint: null,
          discoverable: false,
          approval: nextPolicy.loom.approval,
        });
        setLanView(nextLan);
        setLanDraft({
          enabled: nextLan.enabled,
          host: nextLan.host === "127.0.0.1" ? "" : nextLan.host,
          port: String(nextLan.port),
        });
        if (nextLan.error) pushAppToast({ level: "warning", text: nextLan.error });
      })
      .catch((reason) => {
        if (current === epoch.current) {
          setLoadFailed(true);
          pushAppToast({ level: "error", text: errorMessage(reason) });
        }
      });
    return () => {
      epoch.current += 1;
    };
  }, [open, baseUrl, online]);

  if (!open) return null;

  const ready = Boolean(view && draft && lanView);
  const policyDirty = Boolean(
    view &&
      draft &&
      (draft.name.trim() !== view.loom.name ||
        draft.approval !== view.loom.approval ||
        passwordEnabled !== view.loom.passwordRequired ||
        (passwordEnabled && password.length > 0)),
  );
  const lanDirty = isLoomLanDirty(lanView, lanDraft);
  const dirty = policyDirty || lanDirty;

  async function save() {
    if (running.current || !online || !draft || !view || !lanView) return;
    const trimmedName = draft.name.trim();
    if (!trimmedName) return;
    if (lanDirty) {
      const checkedLan = resolveLoomLanPayload(lanDraft, lanView.host);
      if (!checkedLan.ok) {
        pushAppToast({
          level: "error",
          text:
            checkedLan.error === "portRange"
              ? t("devices.lan.error.portRange")
              : t("devices.lan.error.privateIpv4Required"),
        });
        return;
      }
    }
    if (passwordEnabled && ((!view.loom.passwordRequired && password.length < 8) || (password.length > 0 && password.length < 8))) {
      pushAppToast({ level: "error", text: t("devices.otterConnection.codePlaceholderMin") });
      return;
    }
    const current = epoch.current;
    running.current = true;
    setBusy(true);
    try {
      if (lanDirty) {
        const checkedLan = resolveLoomLanPayload(lanDraft, lanView.host);
        if (!checkedLan.ok) return;
        const nextLan = await saveLoomLanSettings(baseUrl, checkedLan.value);
        if (current !== epoch.current) return;
        setLanView(nextLan);
        setLanDraft({
          enabled: nextLan.enabled,
          host: nextLan.host === "127.0.0.1" ? "" : nextLan.host,
          port: String(nextLan.port),
        });
        if (nextLan.error) pushAppToast({ level: "warning", text: nextLan.error });
      }
      if (policyDirty) {
        const nextLoom = await saveOtterConnectionPolicy(baseUrl, {
          ...draft,
          name: trimmedName,
          ...(!passwordEnabled ? { password: "" } : password ? { password } : {}),
        });
        if (current !== epoch.current) return;
        setView((prev) => (prev ? { ...prev, loom: nextLoom } : prev));
        setDraft((prev) => (prev ? { ...prev, name: nextLoom.name, approval: nextLoom.approval } : prev));
        setPassword("");
      }
      pushAppToast({ level: "info", text: t("devices.otterConnection.savedNotice") });
      onOpenChange(false);
    } catch (reason) {
      if (current === epoch.current) pushAppToast({ level: "error", text: errorMessage(reason) });
    } finally {
      running.current = false;
      if (current === epoch.current) setBusy(false);
    }
  }

  return (
    <Dialog
      open
      title={t("devices.otterConnection.heading")}
      className="loom-device-dialog otter-connection-dialog"
      busy={busy}
      initialFocusRef={nameInput}
      resolveReturnFocus={resolveReturnFocus}
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !busy) onOpenChange(false);
      }}
    >
      {!online ? (
        <Notice tone="warning">{t("devices.otterConnection.offlineNotice")}</Notice>
      ) : !ready && !loadFailed ? (
        <Notice role="status">{t("devices.otterConnection.loading")}</Notice>
      ) : null}
      <form
        className="otter-connection-form"
        aria-label={t("devices.otterConnection.ariaLabel")}
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        {draft ? (
          <fieldset className="otter-connection-dialog__fieldset" disabled={!online || busy || !ready}>
            <div className="otter-connection-dialog__rows">
              <Field label={t("devices.otterConnection.nameLabel")}>
                <Input
                  ref={nameInput}
                  maxLength={80}
                  value={draft.name}
                  onChange={(event) => setDraft({ ...draft, name: event.target.value })}
                  required
                />
              </Field>
              <Field label={t("devices.otterConnection.approvalLabel")}>
                <Select
                  value={draft.approval}
                  onChange={(event) => setDraft({ ...draft, approval: event.target.value as OtterApprovalPolicy })}
                >
                  <option value="manual">{t("devices.otterConnection.approval.manual")}</option>
                  <option value="lan">{t("devices.otterConnection.approval.lan")}</option>
                  <option value="authenticated">{t("devices.otterConnection.approval.authenticated")}</option>
                </Select>
              </Field>
            </div>
            <div className="otter-connection-group">
              <div className="otter-connection-toggle-row">
                <span className="otter-connection-toggle-row__label">{t("devices.otterConnection.codeSwitch")}</span>
                <Switch
                  aria-label={t("devices.otterConnection.codeSwitch")}
                  checked={passwordEnabled}
                  onChange={(event) => setPasswordEnabled(event.target.checked)}
                />
              </div>
              <div className="otter-connection-secret" hidden={!passwordEnabled} inert={!passwordEnabled}>
                <Field label={t("devices.otterConnection.codeAriaLabel")}>
                  <Input
                    aria-label={t("devices.otterConnection.codeAriaLabel")}
                    type="password"
                    autoComplete="new-password"
                    minLength={8}
                    maxLength={256}
                    value={password}
                    disabled={!passwordEnabled}
                    required={passwordEnabled && !view?.loom.passwordRequired}
                    placeholder={
                      view?.loom.passwordRequired
                        ? t("devices.otterConnection.codePlaceholderKeep")
                        : t("devices.otterConnection.codePlaceholderMin")
                    }
                    onChange={(event) => setPassword(event.target.value)}
                  />
                </Field>
              </div>
            </div>
            <LoomLanSettings
              draft={lanDraft}
              disabled={!online || busy || !ready}
              onChange={(patch) => setLanDraft((prev) => ({ ...prev, ...patch }))}
            />
          </fieldset>
        ) : null}
        <div className="loom-device-dialog__actions otter-connection-dialog__actions">
          <Button compact variant="quiet" type="button" disabled={busy} onClick={() => onOpenChange(false)}>
            {t("devices.common.cancel")}
          </Button>
          <Button compact variant="primary" type="submit" loading={busy} disabled={!online || busy || !ready || !dirty}>
            {t("devices.common.save")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
