import { Button, Disclosure, Field, Notice, Select } from "@neuro/ui";
import { useEffect, useRef, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import {
  changeLocalArtConsent, LOCAL_ART_UNTIL_REVOKED_MS, previewLocalArtConsent,
  type LocalArtConsentDecision, type LocalArtConsentPreview,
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
  const [mutation, setMutation] = useState<LocalArtConsentDecision | null>(null);
  const [durationChoice, setDurationChoice] = useState<"temporary" | "permanent" | null>(null);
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
  const activeApproval = approval && approval.validUntilMs > Date.now() &&
    (!approval.devicePublicKey || approval.devicePublicKey === selectedDevice?.publicKey) ? approval : undefined;
  const exactOnlineScope = preview !== null && activeApproval !== undefined && activeApproval.offlineTtlMs === 0 &&
    activeApproval.permissions.length === preview.permissions.length &&
    activeApproval.services.length === preview.services.length &&
    preview.permissions.every((permission) => activeApproval.permissions.includes(permission)) &&
    preview.services.every((service) => activeApproval.services.includes(service));
  const isPermanent = activeApproval?.validUntilMs === LOCAL_ART_UNTIL_REVOKED_MS;
  const supportsPermanent = preview?.supportsPermanentApproval === true;
  const duration = durationChoice ?? (isPermanent ? "permanent" : "temporary");
  const wantsPermanent = supportsPermanent && duration === "permanent";
  const allowDecision = wantsPermanent ? "allow_until_revoked" : "allow";
  const alreadyPermanent = isPermanent && exactOnlineScope && (wantsPermanent || !supportsPermanent);
  const allowLabel = !activeApproval ? "art.consent.allow" : alreadyPermanent ? "art.consent.alreadyPermanent"
    : supportsPermanent && isPermanent !== wantsPermanent ? "art.consent.changeDuration" : "art.consent.renew";
  const busy = disabled || mutation !== null;

  function refresh() {
    setLoaded(false);
    setPreview(null);
    setReload((count) => count + 1);
  }

  async function decide(decision: LocalArtConsentDecision) {
    if (!preview || !selectedDevice?.publicKey || busy || mutating.current) return;
    mutating.current = true;
    setMutation(decision);
    setError(null);
    try {
      await changeLocalArtConsent(baseUrl, preview, deviceId, decision, selectedDevice.publicKey);
      setDurationChoice(null);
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
            <Notice>{tf("art.consent.scope", { version: preview.artVersion })}</Notice>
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
                  onChange={(event) => {
                    setDeviceId(event.target.value);
                    setDurationChoice(null);
                  }}>
                  <option value="">{t("art.consent.selectDevice")}</option>
                  {devices.map((device) =>
                    <option key={device.id} value={device.id}>{device.name} · {device.id}</option>)}
                </Select>
              </Field>
            ) : <Notice role="status">{t("art.consent.noDevice")}</Notice>}
            {deviceId && supportsPermanent ? (
              <Field label={t("art.consent.duration")}>
                <Select aria-label={t("art.consent.duration")} disabled={busy}
                  value={duration}
                  onChange={(event) => setDurationChoice(event.target.value === "permanent" ? "permanent" : "temporary")}>
                  <option value="temporary">{tf("art.consent.durationHours", {
                    hours: String(preview.approvalDurationMs / 3_600_000),
                  })}</option>
                  <option value="permanent">{t("art.consent.durationPermanent")}</option>
                </Select>
              </Field>
            ) : null}
            {deviceId ? (
              <Notice role="status">
                {isPermanent
                  ? t(exactOnlineScope ? "art.consent.allowedPermanently" : "art.consent.differentPermanentScope")
                  : activeApproval
                  ? tf(exactOnlineScope ? "art.consent.allowedUntil" : "art.consent.differentScope", {
                    time: new Date(activeApproval.validUntilMs).toLocaleString(),
                  })
                  : t("art.consent.notAllowed")}
              </Notice>
            ) : null}
            <div className="art-edit-dialog__version-action">
              <Button compact type="button" variant="secondary" loading={mutation !== null && mutation !== "revoke"}
                disabled={busy || !deviceId || alreadyPermanent} onClick={() => void decide(allowDecision)}>
                {t(allowLabel)}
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
