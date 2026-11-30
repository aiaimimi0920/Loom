import { useEffect, useRef, useState } from "react";
import { Badge, Button, Input, Notice, Switch } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { getJson, putJson } from "../../services/loomApi/transport.ts";
import { errorMessage } from "../../services/loomApi/transport.ts";
import "./DeviceConnectionLayout.css";

interface LanView {
  enabled: boolean;
  listening: boolean;
  host: string;
  port: number;
  endpoint: string | null;
  error: string | null;
}

/** LAN listener is separate from local management and requires explicit user opt-in. */
export function LoomLanSettings({ baseUrl, online }: { baseUrl: string; online: boolean }) {
  const { t, tf } = useUiText();
  const [view, setView] = useState<LanView | null>(null);
  const [enabled, setEnabled] = useState(false);
  const [host, setHost] = useState("");
  const [port, setPort] = useState("8766");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const epoch = useRef(0);
  useEffect(() => {
    epoch.current += 1;
    let active = true;
    setView(null);
    setError("");
    setBusy(false);
    if (online)
      void getJson<LanView>(baseUrl, "/v1/otter/connections/lan")
        .then((next) => {
          if (!active) return;
          setView(next);
          setEnabled(next.enabled);
          setHost(next.host === "127.0.0.1" ? "" : next.host);
          setPort(String(next.port));
        })
        .catch((reason) => {
          if (active) setError(errorMessage(reason));
        });
    return () => {
      active = false;
      epoch.current += 1;
    };
  }, [baseUrl, online]);

  async function save() {
    if (busy || !online) return;
    const current = epoch.current;
    setBusy(true);
    setError("");
    try {
      if (!/^\d{4,5}$/.test(port) || Number(port) < 1024 || Number(port) > 65535)
        throw new Error(t("devices.lan.error.portRange"));
      if (enabled && !isPrivateIpv4(host.trim()))
        throw new Error(t("devices.lan.error.privateIpv4Required"));
      const next = await putJson<LanView>(baseUrl, "/v1/otter/connections/lan", {
        enabled,
        host: host.trim(),
        port: Number(port),
      });
      if (current === epoch.current) setView(next);
    } catch (reason) {
      if (current === epoch.current) setError(errorMessage(reason));
    } finally {
      if (current === epoch.current) setBusy(false);
    }
  }
  const lanDirty =
    view !== null &&
    (enabled !== view.enabled ||
      host.trim() !== (view.host === "127.0.0.1" ? "" : view.host) ||
      port !== String(view.port));
  return (
    <form
      className="loom-lan-form"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
      aria-label={t("devices.lan.ariaLabel")}
    >
      <fieldset className="loom-lan-fieldset" disabled={!online || busy || !view}>
        <div className="device-setting-row">
          <div className="device-setting-row__identity">
            <strong>{t("devices.lan.allowSwitch")}</strong>
          </div>
          <div className="device-setting-row__controls">
            <div role="status">
              <Badge tone={view?.listening ? "success" : "neutral"}>
                {view?.listening
                  ? tf("devices.lan.statusListening", { endpoint: view.endpoint ?? "" })
                  : t("devices.lan.statusDisabled")}
              </Badge>
            </div>
            <Switch
              aria-label={t("devices.lan.allowSwitch")}
              checked={enabled}
              onChange={(event) => setEnabled(event.target.checked)}
            />
          </div>
        </div>
        <div className="device-setting-row">
          <div className="device-setting-row__identity">
            <strong>
              {t("devices.lan.hostLabel")} / {t("devices.lan.portLabel")}
            </strong>
          </div>
          <div className="loom-lan-controls">
            <Input
              aria-label={t("devices.lan.hostLabel")}
              className="loom-lan-controls__host"
              placeholder="192.168.1.10"
              value={host}
              maxLength={15}
              onChange={(event) => setHost(event.target.value)}
              required
            />
            <Input
              aria-label={t("devices.lan.portLabel")}
              className="loom-lan-controls__port"
              value={port}
              inputMode="numeric"
              maxLength={5}
              onChange={(event) => setPort(event.target.value)}
              required
            />
            <Button type="submit" variant={lanDirty ? "primary" : "secondary"} loading={busy}>
              {t("devices.common.apply")}
            </Button>
          </div>
        </div>
      </fieldset>
      {(error || view?.error) && (
        <div className="loom-device-sheet__message">
          <Notice tone="danger">{error || view?.error}</Notice>
        </div>
      )}
    </form>
  );
}

/** Do not offer loopback or TUN benchmarking addresses as a usable LAN endpoint. */
export function isPrivateIpv4(host: string): boolean {
  const parts = host.split(".");
  if (parts.length !== 4 || parts.some((part) => !/^\d{1,3}$/.test(part) || Number(part) > 255)) return false;
  const [a, b] = parts.map(Number);
  return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
}
