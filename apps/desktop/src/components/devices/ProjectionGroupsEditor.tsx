import { useState } from "react";
import { Badge, Button, Disclosure, Field, Input, Notice } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type { ProjectionDeviceChoice, ProjectionGroup } from "../../services/loomApi/projectionSettings.ts";
import { projectionGroupNameError } from "../../services/loomApi/projectionSettings.ts";
import { randomId } from "../../services/randomId.ts";
import { ProjectionDeviceChecklist } from "./ProjectionDeviceChecklist";

export function ProjectionGroupsEditor(props: {
  groups: ProjectionGroup[];
  devices: ProjectionDeviceChoice[];
  disabled: boolean;
  onChange: (groups: ProjectionGroup[]) => void;
}) {
  const { t, tf } = useUiText();
  const [name, setName] = useState("");
  return (
    <section className="loom-device-settings__section">
      <header className="settings-group-band">
        <span className="settings-group-band__title">
          <h3>{t("devices.projectionGroups.heading")}</h3>
        </span>
      </header>
      <div className="device-setting-row projection-group-create">
        <div className="device-setting-row__identity">
          <strong>{t("devices.projectionGroups.newNameLabel")}</strong>
        </div>
        <div className="projection-group-create__controls">
          <Input
            aria-label={t("devices.projectionGroups.newNameLabel")}
            value={name}
            maxLength={128}
            disabled={props.disabled}
            onChange={(event) => setName(event.target.value)}
          />
          <Button
            disabled={props.disabled || props.groups.length >= 32 || !!projectionGroupNameError(name.trim())}
            onClick={() => {
              props.onChange([
                ...props.groups,
                { groupId: "group-" + randomId(), name: name.trim(), members: [] },
              ]);
              setName("");
            }}
          >
            {t("devices.projectionGroups.addAction")}
          </Button>
        </div>
      </div>
      {props.groups.map((group) => (
        <Disclosure
          key={group.groupId}
          className="device-disclosure projection-group"
          title={
            <>
              <span className="projection-group__name" title={group.name}>
                {group.name}
              </span>
              <Badge className="projection-group__count">
                {tf("devices.projectionGroups.memberCount", { count: group.members.length })}
              </Badge>
            </>
          }
        >
          <div className="loom-device-settings__fields">
            <Field label={t("devices.projectionGroups.nameLabel")}>
              <Input
                disabled={props.disabled}
                maxLength={128}
                value={group.name}
                aria-invalid={!!projectionGroupNameError(group.name)}
                onChange={(event) =>
                  props.onChange(
                    props.groups.map((item) =>
                      item.groupId === group.groupId ? { ...item, name: event.target.value } : item,
                    ),
                  )
                }
              />
            </Field>
            {projectionGroupNameError(group.name) && (
              <div className="loom-device-sheet__message">
                <Notice tone="danger">{projectionGroupNameError(group.name)}</Notice>
              </div>
            )}
            <div className="device-checklist-block">
              <ProjectionDeviceChecklist
                label={t("devices.projectionGroups.membersLabel")}
                devices={props.devices}
                value={group.members}
                disabled={props.disabled}
                onChange={(members) =>
                  props.onChange(
                    props.groups.map((item) => (item.groupId === group.groupId ? { ...item, members } : item)),
                  )
                }
              />
            </div>
            <div className="device-sheet-footer">
              <Button
                variant="danger"
                aria-label={tf("devices.projectionGroups.removeAriaLabel", { name: group.name })}
                disabled={props.disabled}
                onClick={() => props.onChange(props.groups.filter((item) => item.groupId !== group.groupId))}
              >
                {t("devices.projectionGroups.removeAction")}
              </Button>
            </div>
          </div>
        </Disclosure>
      ))}
    </section>
  );
}
