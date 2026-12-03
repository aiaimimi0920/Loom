// Compact single-dropdown receiver switcher and four MultiSelect policy controls for Sticker Receive Policy.
import { useId } from "react";
import { EmptyState, MultiSelect, Notice, SegmentedControl, Select } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type {
  ProjectionDeviceChoice,
  ProjectionGroup,
  ProjectionReceiveDecision,
  ProjectionReceiveRule,
} from "../../services/loomApi/projectionSettings.ts";
import { ProjectionDeviceChecklist } from "./ProjectionDeviceChecklist";

export function createDefaultReceiveRule(deviceId: string): ProjectionReceiveRule {
  return {
    deviceId,
    policy: "confirm",
    whitelist: { devices: [], groups: [], users: [] },
    blacklist: [],
    blacklistGroups: [],
  };
}

export function ProjectionRulesEditor(props: {
  devices: ProjectionDeviceChoice[];
  groups: ProjectionGroup[];
  rules: ProjectionReceiveRule[];
  selectedDeviceId: string;
  onSelectDeviceId: (deviceId: string) => void;
  disabled: boolean;
  onChange: (rules: ProjectionReceiveRule[]) => void;
}) {
  const { t, tf } = useUiText();
  const policyId = useId();
  const targets = new Map(
    props.devices.filter((device) => !device.peerId).map((device) => [device.deviceId, device.name]),
  );
  for (const item of props.rules) {
    if (!targets.has(item.deviceId)) {
      targets.set(item.deviceId, tf("devices.projection.unavailableDevice", { id: item.deviceId }));
    }
  }

  const firstId = targets.keys().next().value ?? "";
  const activeId = props.selectedDeviceId && targets.has(props.selectedDeviceId) ? props.selectedDeviceId : firstId;

  if (!activeId) {
    return <EmptyState title={t("devices.managed.empty")} compact />;
  }

  const existingRule = props.rules.find((item) => item.deviceId === activeId);
  const rule = existingRule ?? createDefaultReceiveRule(activeId);

  const change = (next: ProjectionReceiveRule) => {
    if (existingRule) {
      props.onChange(props.rules.map((item) => (item.deviceId === next.deviceId ? next : item)));
    } else {
      props.onChange([...props.rules, next]);
    }
  };

  const groupNames = new Map(props.groups.map((group) => [group.groupId, group.name]));
  const groupOptions = props.groups.map((group) => ({
    value: group.groupId,
    label: group.name,
    searchText: group.name,
  }));
  const sep = t("devices.projectionRules.listSeparator");
  const summarizeGroups = (selectedIds: readonly string[]) => {
    if (selectedIds.length === 0) return t("devices.projectionRules.noneSelected");
    const names = selectedIds.map((id) => groupNames.get(id) ?? id);
    if (names.length <= 2) return names.join(sep);
    return tf("devices.projectionRules.selectedCountSummary", {
      count: names.length,
      preview: names.slice(0, 2).join(sep),
    });
  };
  const groupSearch =
    props.groups.length > 6
      ? {
          label: t("devices.projectionRules.searchWhitelistGroupsLabel"),
          emptyMessage: t("devices.projectionRules.noMatchingGroups"),
        }
      : undefined;

  return (
    <section className="projection-rules-editor">
      <Select
        className="projection-receiver-select"
        aria-label={t("devices.projectionRules.receiverLabel")}
        disabled={props.disabled}
        value={activeId}
        onChange={(event) => props.onSelectDeviceId(event.target.value)}
      >
        {[...targets].map(([id, name]) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </Select>

      <div className="projection-rule-card">
        <div className="projection-rule-policy-row">
          <span className="projection-rule-row-label">{t("devices.projectionRules.defaultPolicyLabel")}</span>
          <SegmentedControl<ProjectionReceiveDecision>
            label={t("devices.projectionRules.defaultPolicyLabel")}
            name={policyId}
            disabled={props.disabled}
            value={rule.policy}
            onValueChange={(policy) => change({ ...rule, policy })}
            options={[
              { value: "auto", label: t("devices.projectionRules.policy.auto") },
              { value: "confirm", label: t("devices.projectionRules.policy.confirm") },
              { value: "reject", label: t("devices.projectionRules.policy.reject") },
            ]}
          />
        </div>

        <div className="projection-rule-select-list">
          <ProjectionDeviceChecklist
            key={rule.deviceId + ":whitelist"}
            dropdown
            label={t("devices.projectionRules.whitelistDevicesLabel")}
            devices={props.devices}
            value={rule.whitelist.devices}
            disabled={props.disabled}
            onChange={(devices) => change({ ...rule, whitelist: { ...rule.whitelist, devices } })}
          />

          <div className="projection-group-select" data-empty={rule.whitelist.groups.length === 0 || undefined}>
            <MultiSelect
              compact
              label={t("devices.projectionRules.whitelistGroupsLabel")}
              disabled={props.disabled}
              values={rule.whitelist.groups}
              options={groupOptions}
              empty={t("devices.projectionRules.noGroups")}
              formatSummary={() => summarizeGroups(rule.whitelist.groups)}
              search={groupSearch}
              onValuesChange={(groups) => change({ ...rule, whitelist: { ...rule.whitelist, groups } })}
            />
          </div>

          <ProjectionDeviceChecklist
            key={rule.deviceId + ":blacklist"}
            dropdown
            label={t("devices.projectionRules.blacklistDevicesLabel")}
            devices={props.devices}
            value={rule.blacklist}
            disabled={props.disabled}
            onChange={(blacklist) => change({ ...rule, blacklist })}
          />

          <div className="projection-group-select" data-empty={rule.blacklistGroups.length === 0 || undefined}>
            <MultiSelect
              compact
              label={t("devices.projectionRules.blacklistGroupsLabel")}
              disabled={props.disabled}
              values={rule.blacklistGroups}
              options={groupOptions}
              empty={t("devices.projectionRules.noGroups")}
              formatSummary={() => summarizeGroups(rule.blacklistGroups)}
              search={groupSearch}
              onValuesChange={(blacklistGroups) => change({ ...rule, blacklistGroups })}
            />
          </div>
        </div>

        {rule.whitelist.users.length > 0 ? (
          <Notice tone="warning">
            {tf("devices.projectionRules.userWhitelistUnavailable", { count: rule.whitelist.users.length })}
          </Notice>
        ) : null}
      </div>
    </section>
  );
}
