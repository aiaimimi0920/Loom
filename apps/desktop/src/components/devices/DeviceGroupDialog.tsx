// Compact modal dialog for creating/editing cross-node device groups, grouping candidates by hub origin.
import { useRef } from "react";
import { Button, Checkbox, Dialog, EmptyState, Field, Input } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { virtualHubTierFromPeerId } from "../../services/accountSharingModel.ts";
import { groupChoicesByHub } from "../../services/deviceGroupMembership.ts";
import type { ProjectionPeer } from "../../services/loomApi/projectionPeers.ts";
import {
  projectionDeviceKey,
  projectionGroupNameError,
  type ProjectionDeviceChoice,
  type ProjectionDeviceRef,
  type ProjectionGroup,
} from "../../services/loomApi/projectionSettings.ts";
import { ProjectionDeviceChecklist } from "./ProjectionDeviceChecklist";
import type { DeviceGroupDraft } from "./useDeviceGroupsController";

export function DeviceGroupDialog({
  draft,
  choices,
  peers = [],
  busy,
  online,
  onChange,
  onClose,
  onSave,
  onDelete,
  resolveReturnFocus,
}: {
  draft: DeviceGroupDraft | null;
  choices: ProjectionDeviceChoice[];
  peers?: readonly ProjectionPeer[];
  busy: boolean;
  online: boolean;
  onChange: (next: DeviceGroupDraft) => void;
  onClose: () => void;
  onSave: (group: ProjectionGroup) => Promise<void>;
  onDelete: (group: ProjectionGroup) => Promise<void>;
  resolveReturnFocus?: (target: HTMLElement | null) => HTMLElement | null;
}) {
  const { t, tf } = useUiText();
  const nameRef = useRef<HTMLInputElement>(null);

  if (!draft) return null;

  const { isNew, group } = draft;
  const nameError = projectionGroupNameError(group.name);
  const showInvalid = group.name.length > 0 && Boolean(nameError);

  const hubSections = groupChoicesByHub(choices, t("devices.projectionGroups.localNodeHeading"), peers);
  const selectedKeys = new Set(group.members.map(projectionDeviceKey));

  const toggleMember = (choice: ProjectionDeviceChoice, checked: boolean) => {
    const key = projectionDeviceKey(choice);
    if (checked) {
      if (selectedKeys.has(key) || group.members.length >= 64) return;
      const ref: ProjectionDeviceRef = {
        deviceId: choice.deviceId,
        ...(choice.peerId ? { peerId: choice.peerId } : {}),
      };
      onChange({ ...draft, group: { ...group, members: [...group.members, ref] } });
    } else {
      onChange({
        ...draft,
        group: {
          ...group,
          members: group.members.filter((m) => projectionDeviceKey(m) !== key),
        },
      });
    }
  };

  return (
    <Dialog
      open
      title={isNew ? t("devices.projectionGroups.createTitle") : t("devices.projectionGroups.editTitle")}
      className="loom-device-dialog loom-device-compact-dialog loom-device-group-dialog"
      busy={busy}
      initialFocusRef={nameRef}
      resolveReturnFocus={resolveReturnFocus}
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <form
        className="loom-device-group-form"
        onSubmit={(event) => {
          event.preventDefault();
          void onSave(group);
        }}
      >
        <div className="loom-device-edit-body">
          <Field label={t("devices.projectionGroups.nameLabel")}>
            <Input
              ref={nameRef}
              required
              maxLength={128}
              disabled={busy || !online}
              aria-invalid={showInvalid || undefined}
              placeholder={t("devices.projectionGroups.newNameLabel")}
              value={group.name}
              onChange={(event) => onChange({ ...draft, group: { ...group, name: event.target.value } })}
            />
          </Field>

          <div className="loom-device-group-members">
            {choices.length === 0 ? (
              <EmptyState title={t("devices.projection.noSelectableDevices")} compact />
            ) : choices.length > 12 ? (
              <ProjectionDeviceChecklist
                key={group.groupId}
                label={t("devices.projectionGroups.membersLabel")}
                devices={choices}
                value={group.members}
                disabled={busy || !online}
                onChange={(members) => onChange({ ...draft, group: { ...group, members } })}
              />
            ) : (
              <div className="loom-device-hub-sections" role="group" aria-label={t("devices.projectionGroups.membersLabel")}>
                  {hubSections.map((section) => {
                    const tier = section.isLocal ? null : virtualHubTierFromPeerId(section.hubKey);
                    const heading = section.isLocal
                      ? section.hubName
                      : tier === "account"
                        ? tf("devices.accountSharing.groupSection.sameAccount", { name: section.hubName })
                        : tier === "friend"
                          ? tf("devices.accountSharing.groupSection.friend", { name: section.hubName })
                          : tier === "temp"
                            ? tf("devices.accountSharing.groupSection.temp", { name: section.hubName })
                            : tf("devices.projectionGroups.bridgedNodeHeading", { name: section.hubName });
                    return (
                      <div key={section.hubKey} className="loom-device-hub-section">
                        <div
                          className={`loom-device-hub-section__title${section.isLocal ? "" : " loom-device-hub-section__title--peer"}`}
                        >
                          {heading}
                        </div>
                        <div className="loom-device-hub-section__items">
                          {section.choices.map((choice) => {
                            const key = projectionDeviceKey(choice);
                            const checked = selectedKeys.has(key);
                            return (
                              <Checkbox
                                key={key}
                                label={choice.name}
                                checked={checked}
                                disabled={busy || !online || (!checked && group.members.length >= 64)}
                                onChange={(event) => toggleMember(choice, event.target.checked)}
                              />
                            );
                          })}
                        </div>
                      </div>
                    );
                  })}
              </div>
            )}
          </div>
        </div>

        <div className="loom-device-dialog__actions loom-device-dialog__actions--split">
          {!isNew ? (
            <Button
              compact
              variant="danger"
              type="button"
              aria-label={tf("devices.projectionGroups.removeAriaLabel", { name: group.name })}
              disabled={busy || !online}
              onClick={() => void onDelete(group)}
            >
              {t("devices.projectionGroups.removeAction")}
            </Button>
          ) : (
            <span />
          )}
          <div className="loom-device-dialog__actions-right">
            <Button compact variant="quiet" type="button" disabled={busy} onClick={onClose}>
              {t("devices.common.cancel")}
            </Button>
            <Button
              compact
              variant="primary"
              type="submit"
              loading={busy}
              disabled={busy || !online || Boolean(nameError)}
            >
              {t("devices.common.save")}
            </Button>
          </div>
        </div>
      </form>
    </Dialog>
  );
}
