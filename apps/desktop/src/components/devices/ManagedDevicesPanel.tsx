// Composes managed-device rows and dialogs inside the Gateway-style single-sheet device workspace.
import { Badge, Button, EmptyState, Notice } from "@neuro/ui";
import { useRef } from "react";
import { useUiText } from "../../i18n/index.ts";
import { formatManagedDeviceAddress } from "../../services/managedDeviceGroups.ts";
import { ShellIcon } from "../app/appShell";
import { ManagedDeviceDialogs } from "./ManagedDeviceDialogs";
import { useManagedDevicesController } from "./useManagedDevicesController";

export function ManagedDevicesPanel(props: { baseUrl: string; online: boolean }) {
  const { t, tf } = useUiText();
  const controller = useManagedDevicesController(props);
  const {
    deviceGroups,
    pending,
    loading,
    editingDevice,
    setEditingDevice,
    setSelectedPendingIds,
    setApprovalDialogOpen,
  } = controller;
  const containerRef = useRef<HTMLDivElement>(null);
  const createButton = useRef<HTMLButtonElement>(null);
  const addressLabels = {
    localOtter: t("devices.managed.addressLocalOtter"),
    otterSession: t("devices.managed.addressOtterSession"),
  };
  return (
    <div className="loom-managed-devices" ref={containerRef} tabIndex={-1}>
      <header className="settings-group-band">
        <span className="settings-group-band__title">
          <ShellIcon kind="device" />
          <strong>{t("devices.tabs.devices")}</strong>
        </span>
        {pending.length > 0 ? (
          <div className="loom-managed-devices__pending-actions">
            <span className="loom-managed-devices__pending-count">
              {tf("devices.managed.dialog.pendingBadge", { count: pending.length })}
            </span>
            <Button
              ref={createButton}
              compact
              variant="primary"
              onClick={() => {
                setSelectedPendingIds([]);
                setApprovalDialogOpen(true);
              }}
            >
              {t("devices.managed.approveDevices")}
            </Button>
          </div>
        ) : null}
      </header>
      {loading ? (
        <Notice role="status">{t("devices.managed.loading")}</Notice>
      ) : deviceGroups.length === 0 ? (
        <div className="loom-device-sheet__empty">
          <EmptyState title={t("devices.managed.empty")} compact />
        </div>
      ) : (
        <div className="loom-managed-devices__list">
          {deviceGroups.map((group) => {
            const device = group.primary;
            const selected = Boolean(editingDevice && group.memberIds.includes(editingDevice.id));
            const enabled = device.enabled ?? true;
            const displayAddress = formatManagedDeviceAddress(device.address, addressLabels);
            return (
              <Button
                key={group.key}
                variant="quiet"
                className="loom-managed-device"
                aria-pressed={selected}
                onClick={() => setEditingDevice({ ...device, enabled })}
              >
                <span className="loom-managed-device__icon" aria-hidden="true">
                  <ShellIcon kind="device" />
                </span>
                <span className="loom-managed-device__identity">
                  <strong title={device.name}>{device.name}</strong>
                  <span className="loom-managed-device__address" title={device.address}>
                    {displayAddress}
                  </span>
                </span>
                <Badge tone={device.online ? "success" : "neutral"}>
                  {!enabled
                    ? t("devices.status.disabled")
                    : device.online
                      ? t("devices.status.online")
                      : t("devices.status.offline")}
                </Badge>
              </Button>
            );
          })}
        </div>
      )}
      <ManagedDeviceDialogs
        controller={controller}
        resolveReturnFocus={(target) =>
          target?.isConnected && !target.closest("[hidden], [inert]")
            ? target
            : (createButton.current ?? containerRef.current)
        }
      />
    </div>
  );
}
