import { Button, Select } from "@neuro/ui";
import { useUiText } from "../../../i18n/index.ts";
import {
  type CapabilityModelBinding,
  decodeCapabilityBinding,
  encodeCapabilityBinding,
  type ModelPackageGroups,
} from "../../../services/loomApi/aiModels";

export function CapabilityModelSelector({
  ariaLabel,
  binding,
  groups,
  disabled,
  onChange,
  onConfigureAi,
}: {
  ariaLabel: string;
  binding?: CapabilityModelBinding | null;
  groups: ModelPackageGroups;
  disabled: boolean;
  onChange: (next: CapabilityModelBinding | null) => void;
  onConfigureAi?: () => void;
}) {
  const { t, tf } = useUiText();
  const encoded = encodeCapabilityBinding(binding);
  const allKnownValues = new Set([
    "default",
    ...groups.managed.map((item) => item.value),
    ...groups.gateway1.map((item) => item.value),
    ...groups.gateway2.map((item) => item.value),
  ]);
  const hasOrphanSelection = encoded !== "default" && !allKnownValues.has(encoded);
  const defaultText = groups.defaultModelLabel
    ? tf("settings.ai.capability.followDefaultNamed", { model: groups.defaultModelLabel })
    : `${t("settings.ai.capability.followDefault")} (${t("settings.ai.capability.unconfigured")})`;

  return (
    <div className="capability-model-selector">
      <Select
        className="capability-model-selector__select"
        aria-label={ariaLabel}
        value={encoded}
        disabled={disabled}
        onChange={(event) => onChange(decodeCapabilityBinding(event.currentTarget.value))}
      >
        <option value="default">{defaultText}</option>
        {hasOrphanSelection ? (
          <option value={encoded}>
            {binding?.kind === "external"
              ? `${t("settings.ai.capability.groupLocal")} — ${binding.model}`
              : encoded}
          </option>
        ) : null}
        {groups.managed.length > 0 ? (
          <optgroup label={t("settings.ai.capability.groupLocal")}>
            {groups.managed.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </optgroup>
        ) : null}
        {groups.gateway1.length > 0 ? (
          <optgroup label={t("settings.ai.capability.groupGateway1")}>
            {groups.gateway1.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </optgroup>
        ) : null}
        {groups.gateway2.length > 0 ? (
          <optgroup label={t("settings.ai.capability.groupGateway2")}>
            {groups.gateway2.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </optgroup>
        ) : null}
      </Select>
      {!groups.hasAnyModel && onConfigureAi ? (
        <Button compact variant="quiet" type="button" onClick={onConfigureAi}>
          {t("settings.ai.capability.goConfigure")}
        </Button>
      ) : null}
    </div>
  );
}
