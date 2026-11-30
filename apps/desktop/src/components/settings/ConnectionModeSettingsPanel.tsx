// Desktop/Web server connection mode selector (`local` bundled core vs `remote` LAN Loom server).
import { Button, CopyValue, Field, Input, Select } from "@neuro/ui";
import { useEffect, useRef, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import { pushAppToast } from "../feedback/AppFeedback";
import {
  getLoomConnectionProfile,
  isDesktopTauriShell,
  type LoomConnectionMode,
  type LoomConnectionStatus,
  saveLoomConnectionProfile,
} from "../../services/loomRuntimeTarget";
import { SettingsSectionIcon } from "./settingsModel";

export function ConnectionModeSettingsPanel({ baseUrl, beforeSave, afterSave }: {
  baseUrl: string; beforeSave: () => Promise<void>; afterSave: () => void;
}) {
  const { t, tf } = useUiText();
  const desktopShell = isDesktopTauriShell();
  const [status, setStatus] = useState<LoomConnectionStatus | null>(null);
  const [mode, setMode] = useState<LoomConnectionMode>("local");
  const [remoteUrl, setRemoteUrl] = useState("");
  const [serverLabel, setServerLabel] = useState("");
  const [remoteToken, setRemoteToken] = useState("");
  const [saving, setSaving] = useState(false);
  const savingRef = useRef(false);

  useEffect(() => {
    let cancelled = false;
    void getLoomConnectionProfile()
      .then((loaded) => {
        if (cancelled) return;
        setStatus(loaded);
        setMode(loaded.mode);
        setRemoteUrl(loaded.remoteUrl ?? "");
        setServerLabel(loaded.serverLabel ?? "");
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [baseUrl]);

  if (!desktopShell) {
    return (
      <section className="settings-general-panel" data-setting-id="loom-connection" tabIndex={-1} aria-label={t("settings.connection.ariaLabel")}>
        <header className="settings-general-panel__header settings-group-band">
          <span className="settings-group-band__title">
            <SettingsSectionIcon kind="connection" />
            <strong>{t("settings.connection.modeTitle")}</strong>
          </span>
        </header>
        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{t("settings.connection.webTitle")}</strong>
          </div>
          <div className="settings-network-row__control">
            <CopyValue
              value={baseUrl}
              label={t("common.copy")}
              copiedLabel={t("common.copied")}
              errorLabel={t("common.copyFailed")}
            />
          </div>
        </div>
      </section>
    );
  }

  const isDirty = status === null
    ? mode !== "local"
    : mode !== status.mode ||
      (mode === "remote" && (
        remoteUrl.trim() !== (status.remoteUrl ?? "") ||
        serverLabel.trim() !== (status.serverLabel ?? "") ||
        remoteToken.trim().length > 0
      ));

  const handleSave = async () => {
    if (savingRef.current) return;
    savingRef.current = true;
    setSaving(true);
    try {
      await beforeSave();
      const updated = await saveLoomConnectionProfile({
        mode,
        remoteUrl: mode === "remote" ? remoteUrl.trim() : (remoteUrl.trim() || null),
        serverLabel: serverLabel.trim() || null,
        remoteToken: remoteToken.trim() || null,
        clearRemoteToken: false,
      });
      setStatus(updated);
      setRemoteToken("");
      // Reset every target-owned draft, pending read, and canvas, including same-URL
      // credential changes. Native transport rejects late requests for the old target.
      window.location.reload();
      pushAppToast({
        level: "info",
        text: updated.mode === "remote"
          ? tf("settings.connection.switchedRemote", { url: updated.activeUrl })
          : t("settings.connection.switchedLocal"),
      });
      return;
    } catch (error) {
      pushAppToast({
        level: "error",
        text: error instanceof Error ? error.message : String(error),
      });
      savingRef.current = false;
      setSaving(false);
      afterSave();
    }
  };

  return (
    <section className="settings-general-panel settings-connection-panel" data-setting-id="loom-connection" tabIndex={-1} aria-label={t("settings.connection.ariaLabel")}>
      <header className="settings-general-panel__header settings-group-band">
        <span className="settings-group-band__title">
          <SettingsSectionIcon kind="connection" />
          <strong>{t("settings.connection.modeTitle")}</strong>
        </span>
      </header>
      <div className="settings-network-row">
        <div className="settings-network-row__label">
          <strong>{t("settings.connection.modeSelectAria")}</strong>
          {status?.activeUrl ? <span><code>{status.activeUrl}</code></span> : null}
        </div>
        <div className="settings-connection-mode-control">
          <Select
            aria-label={t("settings.connection.modeSelectAria")}
            value={mode}
            disabled={saving}
            onChange={(event) => setMode(event.target.value as LoomConnectionMode)}
          >
            <option value="local">{t("settings.connection.modeLocal")}</option>
            <option value="remote">{t("settings.connection.modeRemote")}</option>
          </Select>
          {mode === "local" && isDirty ? (
            <Button
              compact
              variant="primary"
              loading={saving}
              disabled={saving}
              onClick={() => void handleSave()}
            >
              {t("settings.connection.save")}
            </Button>
          ) : null}
        </div>
      </div>
      {mode === "remote" ? (
        <div className="settings-connection-fields">
          <Field label={t("settings.connection.remoteUrlLabel")}>
            <Input
              type="url"
              placeholder={t("settings.connection.remoteUrlPlaceholder")}
              value={remoteUrl}
              disabled={saving}
              spellCheck={false}
              onChange={(event) => setRemoteUrl(event.target.value)}
            />
          </Field>
          <Field label={t("settings.connection.serverLabelLabel")}>
            <Input
              type="text"
              placeholder={t("settings.connection.serverLabelPlaceholder")}
              value={serverLabel}
              disabled={saving}
              onChange={(event) => setServerLabel(event.target.value)}
            />
          </Field>
          <div className="settings-connection-token-row">
            <Field label={t("settings.connection.remoteTokenLabel")}>
              <Input
                type="password"
                autoComplete="new-password"
                placeholder={
                  status?.hasRemoteToken
                    ? t("settings.connection.remoteTokenSavedPlaceholder")
                    : t("settings.connection.remoteTokenPlaceholder")
                }
                value={remoteToken}
                disabled={saving}
                onChange={(event) => setRemoteToken(event.target.value)}
              />
            </Field>
            <Button
              variant={isDirty ? "primary" : "secondary"}
              loading={saving}
              disabled={saving || !isDirty}
              onClick={() => void handleSave()}
            >
              {t("settings.connection.save")}
            </Button>
          </div>
        </div>
      ) : null}
    </section>
  );
}
