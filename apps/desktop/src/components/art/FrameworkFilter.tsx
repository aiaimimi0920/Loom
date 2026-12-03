// Renders zero-jitter framework filter pills (replacing legacy checkboxes) alongside workspace actions.
import { Button, Select, Toolbar } from "@neuro/ui";
import type { ReactNode } from "react";
import { useUiText } from "../../i18n/index.ts";
import { frameworkFilterLabel, frameworkIdentity } from "../../services/artHubUi";
import type { LoomFramework } from "../../services/loomApi";

export function FrameworkFilter({
  frameworks,
  selectedFrameworkIds,
  showPills = true,
  onSelectFramework,
  actions,
}: {
  frameworks: LoomFramework[];
  selectedFrameworkIds: ReadonlySet<string> | null;
  showPills?: boolean;
  onSelectFramework: (frameworkId: string | null) => void;
  actions: ReactNode;
}) {
  const { t } = useUiText();
  const options = frameworks.map((framework) => ({
    value: frameworkIdentity(framework),
    label: frameworkFilterLabel(framework),
  }));
  const activeSingleId =
    selectedFrameworkIds !== null && selectedFrameworkIds.size === 1
      ? [...selectedFrameworkIds][0]
      : null;

  return (
    <Toolbar className="framework-filter" role="group" aria-label={t("art.filter.ariaLabel")}>
      {showPills && options.length > 0 ? (
        <div className="framework-filter__options">
          {options.length > 6 ? (
            <Select
              compact
              aria-label={t("art.filter.frameworkLabel")}
              className="loom-art-framework-picker"
              value={activeSingleId ?? "__all__"}
              onChange={(event) =>
                onSelectFramework(event.target.value === "__all__" ? null : event.target.value)
              }
            >
              <option value="__all__">{t("art.filter.all")}</option>
              {options.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </Select>
          ) : (
            <>
              <Button
                compact
                type="button"
                variant="quiet"
                className={`unified-secret-field__pill${selectedFrameworkIds === null ? " unified-secret-field__pill--active" : ""}`}
                aria-pressed={selectedFrameworkIds === null}
                onClick={() => onSelectFramework(null)}
              >
                {t("art.filter.all")}
              </Button>
              {options.map((option) => {
                const isActive = activeSingleId === option.value;
                return (
                  <Button
                    key={option.value}
                    compact
                    type="button"
                    variant="quiet"
                    className={`unified-secret-field__pill${isActive ? " unified-secret-field__pill--active" : ""}`}
                    aria-pressed={isActive}
                    onClick={() => onSelectFramework(isActive ? null : option.value)}
                  >
                    {option.label}
                  </Button>
                );
              })}
            </>
          )}
        </div>
      ) : (
        <div className="framework-filter__options" />
      )}
      <div className="framework-filter__actions">{actions}</div>
    </Toolbar>
  );
}
