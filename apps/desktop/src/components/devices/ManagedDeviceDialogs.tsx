// Standard modal composition for unified Device + Peer Hub approval and device editing.
import {
  Button,
  Checkbox,
  CheckboxGroup,
  Dialog,
  EmptyState,
  Field,
  Input,
  MultiSelect,
  Notice,
  Switch,
} from "@neuro/ui";
import { useRef, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import { selectedGroupIdsForLocalDevice } from "../../services/deviceGroupMembership.ts";
import { removeManagedDevice } from "../../services/loomApi";
import { formatLanEndpointLabel } from "../../services/loomApi/otterConnections.ts";
import { shortPeerSafetyCode } from "../../services/loomApi/projectionPeers.ts";
import { formatManagedDeviceAddress } from "../../services/managedDeviceGroups.ts";
import { pushAppToast } from "../feedback/AppFeedback";
import type { useAccountSharingController } from "./useAccountSharingController.ts";
import type { useDeviceGroupsController } from "./useDeviceGroupsController";
import type { useManagedDevicesController } from "./useManagedDevicesController";
import type { usePeerBridgeController } from "./usePeerBridgeController";

export function ManagedDeviceDialogs({
  controller,
  groupController,
  peerController,
  accountController,
  online = true,
  resolveReturnFocus,
}: {
  controller: ReturnType<typeof useManagedDevicesController>;
  groupController?: ReturnType<typeof useDeviceGroupsController>;
  peerController?: ReturnType<typeof usePeerBridgeController>;
  accountController?: ReturnType<typeof useAccountSharingController>;
  online?: boolean;
  resolveReturnFocus: (target: HTMLElement | null) => HTMLElement | null;
}) {
  const { t, tf } = useUiText();
  const {
    busyId,
    setBusyId,
    approvalDialogOpen,
    setApprovalDialogOpen,
    editingDevice,
    setEditingDevice,
    pending,
    selectedPendingIds,
    setSelectedPendingIds,
    approveSelectedDevices,
    refreshDevices,
    removeDevice,
    saveEditedDevice,
  } = controller;
  const editName = useRef<HTMLInputElement>(null);
  const [groupSelection, setGroupSelection] = useState<{ deviceId: string; ids: string[] } | null>(null);
  const [rejecting, setRejecting] = useState(false);

  const pendingPeers = peerController?.pendingPeers ?? [];
  const selectedPendingPeerIds = peerController?.selectedPendingPeerIds ?? [];
  const setSelectedPendingPeerIds = peerController?.setSelectedPendingPeerIds;
  const pendingFriends = accountController?.pendingFriends ?? [];
  const selectedPendingFriendIds = accountController?.selectedPendingFriendIds ?? [];
  const setSelectedPendingFriendIds = accountController?.setSelectedPendingFriendIds;
  const busy = Boolean(busyId) || Boolean(groupController?.busy) || Boolean(peerController?.busy) || rejecting;
  const totalSelected =
    selectedPendingIds.length + selectedPendingPeerIds.length + selectedPendingFriendIds.length;
  const hasAnyPending = pending.length > 0 || pendingPeers.length > 0 || pendingFriends.length > 0;

  const addressLabels = {
    localOtter: t("devices.managed.addressLocalOtter"),
    otterSession: t("devices.managed.addressOtterSession"),
  };

  const deviceGroupsList = controller.workbenchGroups ?? controller.deviceGroups;
  const matchedDeviceGroup = editingDevice
    ? deviceGroupsList.find((g) => g.memberIds.includes(editingDevice.id) || g.primary.id === editingDevice.id)
    : undefined;
  const memberIds = matchedDeviceGroup ? matchedDeviceGroup.memberIds : editingDevice ? [editingDevice.id] : [];
  const availableGroups = groupController?.groups ?? [];
  const initialGroupIds = editingDevice ? selectedGroupIdsForLocalDevice(availableGroups, memberIds) : [];
  const activeGroupIds =
    editingDevice && groupSelection?.deviceId === editingDevice.id ? groupSelection.ids : initialGroupIds;
  const groupsDirty =
    activeGroupIds.length !== initialGroupIds.length ||
    activeGroupIds.some((id) => !initialGroupIds.includes(id));

  const handleCloseEdit = () => {
    setGroupSelection(null);
    setEditingDevice(null);
  };

  const handleApproveAllSelected = async () => {
    if (totalSelected === 0 || busy) return;
    if (selectedPendingFriendIds.length > 0 && accountController) {
      accountController.handleDecidePendingFriends(selectedPendingFriendIds, []);
      if (selectedPendingIds.length === 0 && selectedPendingPeerIds.length === 0) {
        setApprovalDialogOpen(false);
        return;
      }
    }
    if (selectedPendingPeerIds.length > 0 && peerController) {
      setBusyId("approve-selected");
      const ok = await peerController.decidePeers(selectedPendingPeerIds, []);
      setBusyId(null);
      if (!ok) return;
      if (selectedPendingIds.length === 0) {
        setApprovalDialogOpen(false);
        pushAppToast({
          level: "info",
          text: tf("devices.projectionPeers.toast.approvedCount", { count: selectedPendingPeerIds.length }),
        });
        return;
      }
    }
    if (selectedPendingIds.length > 0) {
      await approveSelectedDevices();
    }
  };

  const handleRejectAllSelected = async () => {
    if (totalSelected === 0 || busy) return;
    setRejecting(true);
    try {
      for (const deviceId of selectedPendingIds) {
        await removeManagedDevice(controller.baseUrl, deviceId);
      }
      if (selectedPendingIds.length > 0) {
        setSelectedPendingIds([]);
        await refreshDevices(true);
      }
      if (selectedPendingPeerIds.length > 0 && peerController) {
        const ok = await peerController.decidePeers([], selectedPendingPeerIds);
        if (!ok) return;
      }
      if (selectedPendingFriendIds.length > 0 && accountController) {
        accountController.handleDecidePendingFriends([], selectedPendingFriendIds);
      }
      setApprovalDialogOpen(false);
      pushAppToast({ level: "info", text: t("devices.managed.toast.rejectedSelected") });
    } catch (error) {
      pushAppToast({
        level: "error",
        text: error instanceof Error ? error.message : t("devices.managed.toast.removeFailed"),
      });
    } finally {
      setRejecting(false);
    }
  };

  const handleSaveEdit = async () => {
    if (!editingDevice) return;
    if (editingDevice.isLocal) {
      if (!groupsDirty || !matchedDeviceGroup || !groupController) return;
      const ok = await groupController.saveLocalDeviceGroups(matchedDeviceGroup, activeGroupIds);
      if (ok) {
        setGroupSelection(null);
        setEditingDevice(null);
        pushAppToast({ level: "info", text: t("devices.managed.toast.saved") });
      }
      return;
    }
    if (groupsDirty && matchedDeviceGroup && groupController) {
      const ok = await groupController.saveLocalDeviceGroups(matchedDeviceGroup, activeGroupIds);
      if (!ok) return;
    }
    await saveEditedDevice();
    setGroupSelection(null);
  };

  return (
    <>
      {approvalDialogOpen ? (
        <Dialog
          open
          title={t("devices.managed.approveModalTitle")}
          className="loom-device-dialog loom-device-compact-dialog"
          busy={busy}
          resolveReturnFocus={resolveReturnFocus}
          onOpenChange={(open) => {
            if (!open && !busy) setApprovalDialogOpen(false);
          }}
        >
          <div className="loom-device-dialog__pending">
            {!hasAnyPending ? (
              <EmptyState title={t("devices.managed.dialog.noPending")} compact />
            ) : (
              <>
                {pending.length > 0 ? (
                  <div className="loom-approval-section">
                    <div className="loom-approval-section__title">
                      {tf("devices.managed.dialog.pendingDevicesHeading", { count: pending.length })}
                    </div>
                    {pending.length > 6 ? (
                      <MultiSelect
                        label={t("devices.managed.dialog.pendingLabel")}
                        values={selectedPendingIds}
                        onValuesChange={setSelectedPendingIds}
                        disabled={busy}
                        search={{
                          label: t("devices.managed.dialog.searchPendingLabel"),
                          placeholder: t("devices.managed.dialog.searchPendingPlaceholder"),
                          emptyMessage: t("devices.common.noMatchingDevices"),
                        }}
                        options={pending.map((device) => ({
                          value: device.id,
                          label: device.name,
                          description: formatManagedDeviceAddress(device.address, addressLabels),
                        }))}
                      />
                    ) : (
                      <div
                        className="loom-device-dialog__choices"
                        role="group"
                        aria-label={t("devices.managed.dialog.pendingLabel")}
                      >
                        {pending.map((device) => {
                          const checked = selectedPendingIds.includes(device.id);
                          return (
                            <Checkbox
                              key={device.id}
                              aria-label={device.name}
                              checked={checked}
                              disabled={busy}
                              onChange={() =>
                                setSelectedPendingIds((ids) =>
                                  checked ? ids.filter((id) => id !== device.id) : [...ids, device.id],
                                )
                              }
                              label={
                                <span className="loom-device-choice">
                                  <strong>{device.name}</strong>
                                  <span>{formatManagedDeviceAddress(device.address, addressLabels)}</span>
                                </span>
                              }
                            />
                          );
                        })}
                      </div>
                    )}
                  </div>
                ) : null}

                {pendingPeers.length > 0 && setSelectedPendingPeerIds ? (
                  <div className="loom-approval-section">
                    <div className="loom-approval-section__title">
                      {tf("devices.projectionPeers.pendingHeading", { count: pendingPeers.length })}
                    </div>
                    <div
                      className="loom-device-dialog__choices"
                      role="group"
                      aria-label={t("devices.projectionPeers.pendingLabel")}
                    >
                      {pendingPeers.map((peer) => {
                        const checked = selectedPendingPeerIds.includes(peer.peerId);
                        return (
                          <Checkbox
                            key={peer.peerId}
                            aria-label={peer.name}
                            checked={checked}
                            disabled={busy}
                            onChange={() =>
                              setSelectedPendingPeerIds((ids) =>
                                checked ? ids.filter((id) => id !== peer.peerId) : [...ids, peer.peerId],
                              )
                            }
                            label={
                              <span className="loom-device-choice">
                                <strong>{peer.name}</strong>
                                <span>
                                  {formatLanEndpointLabel(peer.origin)} ·{" "}
                                  {tf("devices.projectionPeers.safetyCodeLabel", {
                                    code: shortPeerSafetyCode(peer.peerId),
                                  })}
                                </span>
                              </span>
                            }
                          />
                        );
                      })}
                    </div>
                  </div>
                ) : null}

                {pendingFriends.length > 0 && setSelectedPendingFriendIds ? (
                  <div className="loom-approval-section">
                    <div className="loom-approval-section__title">
                      {tf("devices.accountSharing.friends.pendingHeading", { count: pendingFriends.length })}
                    </div>
                    <div
                      className="loom-device-dialog__choices"
                      role="group"
                      aria-label={t("devices.accountSharing.friends.pendingLabel")}
                    >
                      {pendingFriends.map((friendReq) => {
                        const checked = selectedPendingFriendIds.includes(friendReq.requestId);
                        return (
                          <Checkbox
                            key={friendReq.requestId}
                            aria-label={`${friendReq.displayName} ${friendReq.handle}`}
                            checked={checked}
                            disabled={busy}
                            onChange={() =>
                              setSelectedPendingFriendIds((ids) =>
                                checked
                                  ? ids.filter((id) => id !== friendReq.requestId)
                                  : [...ids, friendReq.requestId],
                              )
                            }
                            label={
                              <span className="loom-device-choice">
                                <strong>
                                  {friendReq.displayName} ({friendReq.handle})
                                </strong>
                                <span>{t("devices.accountSharing.friends.pendingRequestHint")}</span>
                              </span>
                            }
                          />
                        );
                      })}
                    </div>
                  </div>
                ) : null}
              </>
            )}
          </div>
          <div className="loom-device-dialog__actions loom-device-dialog__actions--split">
            {hasAnyPending ? (
              <Button
                compact
                variant="danger"
                loading={rejecting}
                disabled={busy || totalSelected === 0}
                onClick={() => void handleRejectAllSelected()}
              >
                {t("devices.managed.dialog.rejectAction")}
              </Button>
            ) : (
              <span />
            )}
            <div className="loom-device-dialog__actions-right">
              <Button compact variant="quiet" onClick={() => setApprovalDialogOpen(false)} disabled={busy}>
                {t("devices.common.cancel")}
              </Button>
              <Button
                compact
                variant="primary"
                onClick={() => void handleApproveAllSelected()}
                loading={busyId === "approve-selected"}
                disabled={busy || totalSelected === 0}
              >
                {t("devices.managed.dialog.approveAction")}
              </Button>
            </div>
          </div>
        </Dialog>
      ) : null}

      {editingDevice ? (
        <Dialog
          open
          title={t("devices.managed.editDialog.title")}
          className="loom-device-dialog loom-device-compact-dialog"
          busy={busy}
          initialFocusRef={editName}
          resolveReturnFocus={resolveReturnFocus}
          onOpenChange={(open) => {
            if (!open && !busy) handleCloseEdit();
          }}
        >
          <div className="loom-device-edit-body">
            <Field label={t("devices.managed.editDialog.nameLabel")}>
              <Input
                ref={editName}
                disabled={busy || editingDevice.isLocal}
                value={editingDevice.name}
                onChange={(event) => setEditingDevice({ ...editingDevice, name: event.target.value })}
              />
            </Field>
            {editingDevice.isLocal ? (
              <Notice tone="info">{t("devices.managed.editDialog.localHostNotice")}</Notice>
            ) : (
              <div className="loom-device-edit-toggle-row">
                <span className="loom-device-edit-toggle-row__label">{t("devices.managed.editDialog.enableSwitch")}</span>
                <Switch
                  aria-label={t("devices.managed.editDialog.enableSwitch")}
                  disabled={busy}
                  checked={editingDevice.enabled ?? true}
                  onChange={(event) => setEditingDevice({ ...editingDevice, enabled: event.target.checked })}
                />
              </div>
            )}
            {availableGroups.length > 0 ? (
              <div className="loom-device-edit-groups">
                {availableGroups.length > 6 ? (
                  <MultiSelect
                    label={t("devices.projectionGroups.deviceGroupsLabel")}
                    disabled={busy || !online}
                    values={activeGroupIds}
                    options={availableGroups.map((group) => ({ value: group.groupId, label: group.name }))}
                    search={{
                      label: t("devices.projectionGroups.searchDeviceGroupsLabel"),
                      emptyMessage: t("devices.projectionRules.noMatchingGroups"),
                    }}
                    onValuesChange={(ids) => setGroupSelection({ deviceId: editingDevice.id, ids })}
                  />
                ) : (
                  <CheckboxGroup
                    label={t("devices.projectionGroups.deviceGroupsLabel")}
                    disabled={busy || !online}
                    values={activeGroupIds}
                    options={availableGroups.map((group) => ({ value: group.groupId, label: group.name }))}
                    orientation="vertical"
                    onValuesChange={(ids) => setGroupSelection({ deviceId: editingDevice.id, ids })}
                  />
                )}
              </div>
            ) : null}
          </div>
          <div className="loom-device-dialog__actions loom-device-dialog__actions--split">
            {!editingDevice.isLocal ? (
              <Button compact variant="danger" disabled={busy} onClick={() => void removeDevice(editingDevice)}>
                {t("devices.common.delete")}
              </Button>
            ) : (
              <span />
            )}
            <div className="loom-device-dialog__actions-right">
              <Button compact variant="quiet" disabled={busy} onClick={handleCloseEdit}>
                {t("devices.common.cancel")}
              </Button>
              {!editingDevice.isLocal || availableGroups.length > 0 ? (
                <Button
                  compact
                  variant="primary"
                  disabled={busy || !online || (editingDevice.isLocal && !groupsDirty)}
                  loading={busy}
                  onClick={() => void handleSaveEdit()}
                >
                  {t("devices.common.save")}
                </Button>
              ) : null}
            </div>
          </div>
        </Dialog>
      ) : null}
    </>
  );
}
