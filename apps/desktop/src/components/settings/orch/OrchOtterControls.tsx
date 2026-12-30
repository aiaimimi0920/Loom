// Batch selection is local UI state; enabling compute never comes from a checkbox or poll.
import { Badge, Button, Checkbox, ConfirmDialog, Notice } from "@neuro/ui";
import { useState } from "react";
import { useUiText } from "../../../i18n/index.ts";
import { otterAllowed, otterBatchLimit, type OtterComputeCommand, type OtterComputeDevice } from "../../../services/loomApi/orchOtter";
import type { OrchCommand, OrchSnapshot } from "../../../services/loomApi/orchStatus";
import { SettingsGroupBand } from "../settingsModel";

interface Props {
  view: OrchSnapshot;
  busy?: "refresh" | OrchCommand["kind"];
  submit: (command: OtterComputeCommand) => void;
}

function DeviceState({ device }: { device: OtterComputeDevice }) {
  const { t } = useUiText();
  const { online, enabled, status, version, herdr } = device;
  const tone = status === "connected" ? "success" : status === "failed" ? "danger"
    : ["unsupported", "awaiting_consent", "busy", "restored"].includes(status) ? "warning"
    : status === "offline" ? "neutral" : "info";
  return <span className="settings-orch__signals">
    <Badge tone={online ? "success" : "neutral"}>{t(online ? "common.online" : "common.offline")}</Badge>
    <Badge tone={enabled ? "info" : "neutral"}>{t(enabled ? "common.enabled" : "common.disabled")}</Badge>
    {status !== "disabled" && <Badge tone={tone}>{t(`settings.orch.otter.${status}`)}</Badge>}
    {version && <code>{version}</code>}
    {herdr && <Badge tone="info">Herdr</Badge>}
  </span>;
}

function DeviceSelection({ view, busy, submit, devices }: Props & { devices: OtterComputeDevice[] }) {
  const { t, tf } = useUiText();
  const [chosen, setChosen] = useState<string[]>([]);
  const [confirm, setConfirm] = useState<OtterComputeCommand>();
  const selected = new Set(chosen);
  const selectable = devices.filter(d => d.enabled || otterAllowed(view, d, "enable"));
  const clear = chosen.length > 0 && (chosen.length >= selectable.length || selectable.length > otterBatchLimit);
  const selectedRows = devices.filter(d => selected.has(d.hostId));
  const label = (command: OtterComputeCommand) => tf(`settings.orch.otter.action.${command.action}`, { count: command.deviceIds.length });
  const actionButton = (action: OtterComputeCommand["action"]) => {
    const deviceIds = selectedRows.filter(d => otterAllowed(view, d, action)).map(d => d.hostId);
    const command: OtterComputeCommand = { kind: "otter-compute", action, deviceIds };
    return <Button compact variant={action === "enable" ? "secondary" : "quiet"}
      disabled={!!busy || !deviceIds.length} onClick={() => action === "update" ? submit(command) : setConfirm(command)}>
      {label(command)}
    </Button>;
  };

  return <>
    <div className="settings-orch__devices" role="group" aria-label={t("settings.orch.otter.title")}>
      {devices.map(device => {
        const { hostId, name, issue } = device;
        const checked = selected.has(hostId);
        const disabled = !device.enabled && !otterAllowed(view, device, "enable");
        return <div key={hostId} className="settings-orch__row settings-orch__device" data-selected={checked}>
          <Checkbox aria-label={`${name} · ${hostId}`} checked={checked}
            disabled={!!busy || (!checked && (disabled || chosen.length >= otterBatchLimit))}
            onChange={() => setChosen(ids => checked ? ids.filter(id => id !== hostId) : [...ids, hostId])}
            label={<span className="settings-orch__identity"><strong>{name}</strong><code>{hostId}</code></span>} />
          <DeviceState device={device} />
          {issue && <span className="settings-orch__issue">{t(`settings.orch.error.${issue}`)}</span>}
        </div>;
      })}
    </div>
    <div className="settings-orch__row settings-orch__actions" aria-busy={busy === "otter-compute"}>
      <Button compact variant="quiet" disabled={!!busy || !selectable.length || (!clear && selectable.length > otterBatchLimit)}
        onClick={() => setChosen(clear ? [] : selectable.map(d => d.hostId))}>
        {t(clear ? "settings.orch.otter.clear" : "settings.orch.otter.all")}
      </Button>
      <span role="status">{busy === "otter-compute" ? t("common.loading") : tf("settings.orch.otter.selected", { count: chosen.length })}</span>
      {actionButton("enable")}{actionButton("update")}{actionButton("disable")}
    </div>
    {selectable.length > otterBatchLimit && <Notice tone="warning">{tf("settings.orch.otter.limit", { count: otterBatchLimit })}</Notice>}
    {confirm && <ConfirmDialog open dismissOnOutside title={label(confirm)} confirmLabel={label(confirm)}
      cancelLabel={t("common.cancel")} danger={confirm.action === "disable"}
      description={confirm.action === "enable" ? tf("settings.orch.otter.confirm.enable", { origin: view.audience ?? "" })
        : t("settings.orch.otter.confirm.disable")}
      onOpenChange={open => { if (!open) setConfirm(undefined); }}
      onConfirm={() => { setConfirm(undefined); submit(confirm); }}>
      <ul className="settings-orch__targets">
        {devices.filter(d => confirm.deviceIds.includes(d.hostId)).map(d => <li key={d.hostId}>
          <strong>{d.name}</strong> · <code>{d.hostId}</code>
        </li>)}
      </ul>
    </ConfirmDialog>}
  </>;
}

export function OrchOtterControls(props: Props) {
  const { t } = useUiText();
  const fleet = props.view.otter;
  const devices = fleet?.devices;
  // Never move a selection or confirmation across identity or permission changes.
  const scope = JSON.stringify([fleet?.packageConfigured, devices?.map(d => [d.hostId, d.name, d.enabled])]);
  return <section className="settings-orch__otter" aria-label={t("settings.orch.otter.title")}>
    <SettingsGroupBand icon="connection" title={t("settings.orch.otter.title")} />
    {!devices ? <Notice tone="warning" role="status">{t("settings.orch.otter.unavailable")}</Notice>
      : devices.length === 0 ? <div className="settings-orch__row" role="status">{t("settings.orch.otter.empty")}</div>
      : <>
        {!fleet.packageConfigured && props.view.compute?.packageConfigured !== false && (
          <Notice tone="warning" role="status">{t("settings.orch.error.source")}</Notice>
        )}
        <DeviceSelection key={scope} {...props} devices={devices} />
      </>}
  </section>;
}
