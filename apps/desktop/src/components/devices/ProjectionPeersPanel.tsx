import { useEffect, useRef, useState } from "react";
import { Badge, Button, CopyValue, Disclosure, EmptyState, Field, Input, Notice, Switch } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import {
  listProjectionPeers,
  probeProjectionPeer,
  removeProjectionPeer,
  saveProjectionPeer,
  type ProjectionPeer,
  type ProjectionPeerState,
} from "../../services/loomApi/projectionPeers.ts";
import { errorMessage } from "../../services/loomApi/transport.ts";
import { requestAppConfirmation } from "../feedback/AppFeedback";
import "./ProjectionPeersPanel.css";
import "./DeviceConnectionLayout.css";

const emptyPeer = (): ProjectionPeer => ({ peerId: "", publicKey: "", name: "", origin: "", enabled: true });

export function ProjectionPeersPanel({ baseUrl, online }: { baseUrl: string; online: boolean }) {
  const { t, tf } = useUiText();
  const trustWarning = t("devices.projectionPeers.trustWarning");
  const [state, setState] = useState<ProjectionPeerState | null>(null);
  const [draft, setDraft] = useState<ProjectionPeer>(emptyPeer);
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const active = useRef(0);
  const inFlight = useRef(false);
  useEffect(() => {
    const generation = ++active.current;
    setState(null);
    setError("");
    setNotice("");
    setDraft(emptyPeer());
    setEditing(false);
    inFlight.current = online;
    setBusy(online);
    if (online)
      void listProjectionPeers(baseUrl)
        .then((next) => {
          if (active.current === generation) setState(next);
        })
        .catch((reason: unknown) => {
          if (active.current === generation) setError(errorMessage(reason));
        })
        .finally(() => {
          if (active.current === generation) {
            inFlight.current = false;
            setBusy(false);
          }
        });
    return () => {
      active.current++;
    };
  }, [baseUrl, online]);

  async function run(action: () => Promise<void>) {
    if (!online || inFlight.current) return;
    const generation = active.current;
    inFlight.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await action();
    } catch (reason) {
      if (active.current === generation) {
        setError(tf("devices.projectionPeers.error.withRetryHint", { reason: errorMessage(reason) }));
      }
    } finally {
      if (active.current === generation) {
        inFlight.current = false;
        setBusy(false);
      }
    }
  }
  function validGeneration(generation: number) {
    return active.current === generation;
  }
  async function refresh() {
    const generation = active.current;
    const next = await listProjectionPeers(baseUrl);
    if (validGeneration(generation)) setState(next);
  }
  async function mutate(remove: boolean) {
    if (!state) return;
    const generation = active.current;
    const accepted = await requestAppConfirmation({
      title: remove ? t("devices.projectionPeers.confirmRemove.title") : t("devices.projectionPeers.confirmSave.title"),
      message: trustWarning,
      confirmLabel: remove ? t("devices.projectionPeers.confirmRemove.confirm") : t("devices.common.save"),
    });
    if (!accepted || !validGeneration(generation)) return;
    const next = remove
      ? await removeProjectionPeer(baseUrl, state.revision, draft.peerId)
      : await saveProjectionPeer(baseUrl, state.revision, {
          ...draft,
          name: draft.name.trim(),
          origin: draft.origin.trim(),
          peerId: draft.peerId.trim(),
          publicKey: draft.publicKey.trim(),
          certificate: draft.certificate?.trim() || undefined,
        });
    if (!validGeneration(generation)) return;
    setState(next);
    setDraft(emptyPeer());
    setEditing(false);
    setNotice(remove ? t("devices.projectionPeers.notice.removed") : t("devices.projectionPeers.notice.saved"));
  }
  async function probe(peer: ProjectionPeer) {
    if (!state) return;
    const generation = active.current;
    await probeProjectionPeer(baseUrl, state.revision, peer.peerId);
    if (validGeneration(generation)) setNotice(tf("devices.projectionPeers.notice.verified", { name: peer.name }));
  }
  const disabled = busy || !online;
  return (
    <section
      className="loom-device-settings projection-peers"
      aria-label={t("devices.projectionPeers.ariaLabel")}
      aria-busy={busy || undefined}
    >
      {error && (
        <div className="loom-device-sheet__message">
          <Notice tone="danger">{error}</Notice>
        </div>
      )}
      {notice && (
        <div className="loom-device-sheet__message">
          <Notice tone="success">{notice}</Notice>
        </div>
      )}
      {busy && !state ? (
        <div className="loom-device-sheet__message">
          <Notice role="status">{t("devices.managed.loading")}</Notice>
        </div>
      ) : null}
      {!busy && !error && !state ? (
        <div className="loom-device-sheet__empty">
          <EmptyState title={t("devices.projectionPeers.empty")} compact />
        </div>
      ) : null}
      {state && (
        <>
          <Disclosure className="device-disclosure" title={t("devices.projectionPeers.localIdentityTitle")}>
            <div className="loom-device-settings__fields">
              <Field label={t("devices.projectionPeers.fingerprintLabel")}>
                <CopyValue
                  value={state.identity.peerId}
                  label={tf("common.copyFieldAria", { label: t("devices.projectionPeers.fingerprintLabel") })}
                  copiedLabel={t("common.copied")}
                  errorLabel={t("common.copyFailed")}
                />
              </Field>
              <Field label={t("devices.projectionPeers.publicKeyLabel")}>
                <CopyValue
                  value={state.identity.publicKey}
                  label={tf("common.copyFieldAria", { label: t("devices.projectionPeers.publicKeyLabel") })}
                  copiedLabel={t("common.copied")}
                  errorLabel={t("common.copyFailed")}
                />
              </Field>
              {state.localConnection && <>
                <Field label={t("devices.projectionPeers.localOriginLabel")}>
                  <CopyValue
                    value={state.localConnection.origin}
                    label={tf("common.copyFieldAria", { label: t("devices.projectionPeers.localOriginLabel") })}
                    copiedLabel={t("common.copied")}
                    errorLabel={t("common.copyFailed")}
                  />
                </Field>
                <Field label={t("devices.projectionPeers.localCertLabel")}>
                  <CopyValue
                    value={state.localConnection.certificate}
                    label={tf("common.copyFieldAria", { label: t("devices.projectionPeers.localCertLabel") })}
                    copiedLabel={t("common.copied")}
                    errorLabel={t("common.copyFailed")}
                  />
                </Field>
              </>}
            </div>
          </Disclosure>
          <header className="settings-group-band">
            <span className="settings-group-band__title">
              <h3>{t("devices.tabs.projection")}</h3>
            </span>
            <Button compact variant="quiet" type="button" disabled={disabled} onClick={() => void run(refresh)}>
              {t("devices.projectionPeers.refreshAction")}
            </Button>
          </header>
          {state.peers.length === 0 ? (
            <div className="loom-device-sheet__empty">
              <EmptyState title={t("devices.projectionPeers.empty")} compact />
            </div>
          ) : (
            <div className="projection-peer-list">
              {state.peers.map((peer) => (
                <div className="device-setting-row projection-peer" key={peer.peerId}>
                  <div className="projection-peer__identity">
                    <span className="projection-peer__title">
                      <strong>{peer.name}</strong>
                      <Badge tone={peer.enabled ? "success" : "neutral"}>
                        {peer.enabled ? t("devices.status.enabled") : t("devices.status.deactivated")}
                      </Badge>
                    </span>
                    <code>{peer.origin}</code>
                  </div>
                  <div className="loom-device-settings__actions">
                    <Button
                      compact
                      variant="quiet"
                      aria-label={tf("devices.projectionPeers.editPeerAriaLabel", { name: peer.name })}
                      disabled={disabled}
                      onClick={() => {
                        setDraft({ ...peer });
                        setEditing(true);
                        setNotice("");
                      }}
                    >
                      {t("devices.common.edit")}
                    </Button>
                    <Button
                      compact
                      aria-label={tf("devices.projectionPeers.verifyPeerAriaLabel", { name: peer.name })}
                      disabled={disabled || !peer.enabled}
                      onClick={() => void run(() => probe(peer))}
                    >
                      {t("devices.projectionPeers.verifyAction")}
                    </Button>
                  </div>
                </div>
              ))}
            </div>
          )}
          <form
            className="projection-peers-form"
            onSubmit={(event) => {
              event.preventDefault();
              void run(() => mutate(false));
            }}
          >
            <header className="settings-group-band">
              <span className="settings-group-band__title">
                <h3>{editing ? t("devices.projectionPeers.editHeading") : t("devices.projectionPeers.addHeading")}</h3>
              </span>
            </header>
            <fieldset className="loom-device-settings__fields" disabled={disabled}>
              <Field label={t("devices.common.name")}>
                <Input
                  required
                  maxLength={128}
                  value={draft.name}
                  onChange={(event) => setDraft({ ...draft, name: event.target.value })}
                />
              </Field>
              <Field label={t("devices.projectionPeers.peerOriginLabel")}>
                <Input
                  required
                  maxLength={256}
                  placeholder="https://loom.example.test"
                  value={draft.origin}
                  onChange={(event) => setDraft({ ...draft, origin: event.target.value })}
                />
              </Field>
              <Field label={t("devices.projectionPeers.peerFingerprintLabel")}>
                <Input
                  required
                  readOnly={editing}
                  maxLength={69}
                  value={draft.peerId}
                  onChange={(event) => setDraft({ ...draft, peerId: event.target.value })}
                />
              </Field>
              <Field label={t("devices.projectionPeers.peerPublicKeyLabel")}>
                <Input
                  required
                  readOnly={editing}
                  maxLength={44}
                  value={draft.publicKey}
                  onChange={(event) => setDraft({ ...draft, publicKey: event.target.value })}
                />
              </Field>
              <Field label={t("devices.projectionPeers.peerCertLabel")}>
                <Input maxLength={8192} value={draft.certificate ?? ""}
                  onChange={(event) => setDraft({ ...draft, certificate: event.target.value })} />
              </Field>
              <div className="device-setting-row">
                <div className="device-setting-row__identity">
                  <strong>{t("devices.projectionPeers.enablePeerSwitch")}</strong>
                </div>
                <Switch
                  aria-label={t("devices.projectionPeers.enablePeerSwitch")}
                  checked={draft.enabled}
                  onChange={(event) => setDraft({ ...draft, enabled: event.target.checked })}
                />
              </div>
            </fieldset>
            <div className="device-sheet-footer">
              <Button
                variant="quiet"
                disabled={disabled}
                onClick={() => {
                  setDraft(emptyPeer());
                  setEditing(false);
                }}
              >
                {t("devices.projectionPeers.clearAction")}
              </Button>
              {editing && (
                <Button variant="danger" disabled={disabled} onClick={() => void run(() => mutate(true))}>
                  {t("devices.projectionPeers.removeAction")}
                </Button>
              )}
              <Button type="submit" variant="primary" disabled={disabled || (!editing && state.peers.length >= 16)}>
                {t("devices.projectionPeers.saveAction")}
              </Button>
            </div>
          </form>
        </>
      )}
    </section>
  );
}
