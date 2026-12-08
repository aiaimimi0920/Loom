import { Button, Disclosure, Field, Notice, Select } from "@neuro/ui";
import { useEffect, useRef, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import {
  changeLocalArtConsent, previewLocalArtConsent, type LocalArtConsentPreview,
} from "../../services/loomApi/localArtConsent.ts";
import { listManagedDevices, pairedOtterSettingsDevices } from "../../services/loomApi/otter.ts";
import type { LoomManagedDevice } from "../../services/loomApi/otterTypes.ts";
import { errorMessage } from "../../services/loomApi/transport.ts";

export function ArtOtterConsent({ baseUrl, artId, disabled }: {
  baseUrl: string;
  artId: string;
  disabled: boolean;
}) {
  const { t, tf } = useUiText();
  const [preview, setPreview] = useState<LocalArtConsentPreview | null>(null);
  const [devices, setDevices] = useState<LoomManagedDevice[]>([]);
  const [deviceId, setDeviceId] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [mutation, setMutation] = useState<"allow" | "revoke" | null>(null);
  const mutating = useRef(false);
  const [reload, setReload] = useState(0);
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    let active = true;
    void Promise.all([previewLocalArtConsent(baseUrl, artId), listManagedDevices(baseUrl)])
      .then(([scope, result]) => {
        if (!active) return;
        const paired = pairedOtterSettingsDevices(result.devices);
        setDevices(paired);
        setDeviceId((id) => paired.some((device) => device.id === id) ? id : "");
        setPreview(scope);
      })
      .catch((cause: unknown) => { if (active) setError(errorMessage(cause)); })
      .finally(() => { if (active) setLoaded(true); });
    return () => { active = false; };
  }, [baseUrl, artId, reload]);

  const approval = preview?.approvals.find((row) => row.deviceId === deviceId);
  const selectedDevice = devices.find((device) => device.id === deviceId);
  const allowed = approval && approval.validUntilMs > Date.now() &&
    (!approval.devicePublicKey || approval.devicePublicKey === selectedDevice?.publicKey);
  const exactOnlineScope = preview && allowed && approval.offlineTtlMs === 0 &&
    approval.permissions.length === preview.permissions.length &&
    approval.services.length === preview.services.length &&
    preview.permissions.every((permission) => approval.permissions.includes(permission)) &&
    preview.services.every((service) => approval.services.includes(service));
  const busy = disabled || mutation !== null;

  function refresh() {
    setLoaded(false);
    setPreview(null);
    setReload((count) => count + 1);
  }

  async function decide(decision: "allow" | "revoke") {
    if (!preview || !selectedDevice?.publicKey || busy || mutating.current) return;
    mutating.current = true;
    setMutation(decision);
    setError(null);
    try {
      await changeLocalArtConsent(baseUrl, preview, deviceId, decision, selectedDevice.publicKey);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      refresh();
      mutating.current = false;
      setMutation(null);
    }
  }

  const permissionLabel = {
    local_state: t("art.consent.localState"),
    preview: t("art.consent.preview"),
    loom_service: t("art.consent.service"),
    workspace_result: t("art.consent.workspaceResult"),
  } as const;

  return (
    <Disclosure className="art-edit-dialog__optional" title={t("art.consent.title")}>
      <div className="art-edit-dialog__consent">
        {error ? <Notice role="alert" tone="danger">{error}</Notice> : null}
        {!loaded ? <Notice role="status">{t("art.common.loading")}</Notice> : null}
        {loaded && !preview ? (
          <Button compact type="button" variant="secondary" disabled={busy}
            onClick={() => { setError(null); refresh(); }}>
            {t("art.consent.reload")}
          </Button>
        ) : null}
        {preview ? (
          <>
            <Notice>{tf("art.consent.scope", {
              version: preview.artVersion,
              hours: String(preview.approvalDurationMs / 3_600_000),
            })}</Notice>
            <div title={preview.packageDigest}>
              <code>{preview.packageDigest.slice(0, 12)}</code>
            </div>
            <div>
              <strong>{t("art.consent.permissions")}</strong>
              <ul>
                {preview.permissions.map((permission) => <li key={permission}>{permissionLabel[permission]}</li>)}
                {preview.services.map((service) => <li key={service}><code>{service}</code></li>)}
              </ul>
            </div>
            {devices.length ? (
              <Field label={t("art.consent.device")}>
                <Select aria-label={t("art.consent.device")} value={deviceId} disabled={busy}
                  onChange={(event) => setDeviceId(event.target.value)}>
                  <option value="">{t("art.consent.selectDevice")}</option>
                  {devices.map((device) =>
                    <option key={device.id} value={device.id}>{device.name} · {device.id}</option>)}
                </Select>
              </Field>
            ) : <Notice role="status">{t("art.consent.noDevice")}</Notice>}
            {deviceId ? (
              <Notice role="status">
                {allowed
                  ? tf(exactOnlineScope ? "art.consent.allowedUntil" : "art.consent.differentScope", {
                    time: new Date(approval.validUntilMs).toLocaleString(),
                  })
                  : t("art.consent.notAllowed")}
              </Notice>
            ) : null}
            <div className="art-edit-dialog__version-action">
              <Button compact type="button" variant="secondary" loading={mutation === "allow"}
                disabled={busy || !deviceId} onClick={() => void decide("allow")}>
                {allowed ? t("art.consent.renew") : t("art.consent.allow")}
              </Button>
              {approval ? (
                <Button compact type="button" variant="quiet" loading={mutation === "revoke"}
                  disabled={busy} onClick={() => void decide("revoke")}>
                  {t("art.consent.revoke")}
                </Button>
              ) : null}
            </div>
          </>
        ) : null}
      </div>
    </Disclosure>
  );
}
