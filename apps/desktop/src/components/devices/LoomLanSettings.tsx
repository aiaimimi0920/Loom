// Controlled LAN listener switch and compact IP:Port endpoint row inside the access policy dialog.
import { Input, Switch } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { isPrivateIpv4, type LoomLanDraft } from "../../services/loomApi/otterConnections.ts";

export { isPrivateIpv4 };

export function LoomLanSettings({
  draft,
  disabled = false,
  onChange,
}: {
  draft: LoomLanDraft;
  disabled?: boolean;
  onChange: (patch: Partial<LoomLanDraft>) => void;
}) {
  const { t } = useUiText();
  return (
    <div className="otter-connection-group loom-lan-section" role="group" aria-label={t("devices.lan.ariaLabel")}>
      <div className="otter-connection-toggle-row">
        <span className="otter-connection-toggle-row__label">{t("devices.lan.allowSwitch")}</span>
        <Switch
          aria-label={t("devices.lan.allowSwitch")}
          checked={draft.enabled}
          disabled={disabled}
          onChange={(event) => onChange({ enabled: event.target.checked })}
        />
      </div>
      <div className="loom-lan-fields" hidden={!draft.enabled} inert={!draft.enabled}>
        <span className="otter-connection-row-label">{t("devices.lan.endpointLabel")}</span>
        <div className="loom-lan-endpoint">
          <Input
            aria-label={t("devices.lan.hostLabel")}
            className="loom-lan-endpoint__host"
            placeholder="192.168.1.10"
            value={draft.host}
            maxLength={15}
            disabled={disabled || !draft.enabled}
            required={draft.enabled}
            onChange={(event) => onChange({ host: event.target.value })}
          />
          <span className="loom-lan-endpoint__colon" aria-hidden="true">
            :
          </span>
          <Input
            aria-label={t("devices.lan.portLabel")}
            className="loom-lan-endpoint__port"
            value={draft.port}
            inputMode="numeric"
            maxLength={5}
            disabled={disabled || !draft.enabled}
            required={draft.enabled}
            onChange={(event) => onChange({ port: event.target.value })}
          />
        </div>
      </div>
    </div>
  );
}
