// Shared secret field allowing direct input or 1-click reference to a hosted third-party account.
import type { Ref } from "react";
import { Button, Input, Select } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type { HostedAccountSummary } from "../../services/hostedAccounts";
import { formatHostedAccountOptionLabel } from "./useHostedSecretOptions";

export type SecretInputSourceMode = "direct" | "hosted";

export function hostedAccountCompositeKey(entry: HostedAccountSummary): string {
  return `${entry.source}:${entry.id}`;
}

export function UnifiedSecretField({
  id,
  label,
  ariaLabel,
  mode,
  value,
  selectedHostedKey,
  hostedAccounts,
  saved,
  disabled,
  inputRef,
  onModeChange,
  onValueChange,
  onHostedKeyChange,
}: {
  id?: string;
  label: string;
  ariaLabel?: string;
  mode: SecretInputSourceMode;
  value: string;
  selectedHostedKey: string;
  hostedAccounts: readonly HostedAccountSummary[];
  saved?: boolean;
  disabled?: boolean;
  inputRef?: Ref<HTMLInputElement>;
  onModeChange: (mode: SecretInputSourceMode) => void;
  onValueChange: (value: string) => void;
  onHostedKeyChange: (compositeKey: string) => void;
}) {
  const { t } = useUiText();

  return (
    <div className="unified-secret-field">
      <div className="unified-secret-field__head">
        <span className="unified-secret-field__label">{label}</span>
        <div className="unified-secret-field__modes" role="group" aria-label={label}>
          <Button
            compact
            type="button"
            variant="quiet"
            className={`unified-secret-field__pill${mode === "direct" ? " unified-secret-field__pill--active" : ""}`}
            aria-pressed={mode === "direct"}
            disabled={disabled}
            onClick={() => onModeChange("direct")}
          >
            {t("account.vault.secretModeDirect")}
          </Button>
          <Button
            compact
            type="button"
            variant="quiet"
            className={`unified-secret-field__pill${mode === "hosted" ? " unified-secret-field__pill--active" : ""}`}
            aria-pressed={mode === "hosted"}
            disabled={disabled}
            onClick={() => {
              onModeChange("hosted");
              if (!selectedHostedKey && hostedAccounts[0]) {
                onHostedKeyChange(hostedAccountCompositeKey(hostedAccounts[0]));
              }
            }}
          >
            {t("account.vault.secretModeHosted")}
          </Button>
        </div>
      </div>

      {mode === "direct" ? (
        <Input
          id={id}
          ref={inputRef}
          type="password"
          autoComplete="new-password"
          aria-label={ariaLabel ?? label}
          placeholder={saved ? t("account.vault.dialog.keepExistingSecretPlaceholder") : undefined}
          value={value}
          disabled={disabled}
          onChange={(event) => onValueChange(event.target.value)}
        />
      ) : (
        <Select
          id={id}
          aria-label={ariaLabel ?? label}
          value={selectedHostedKey}
          disabled={disabled || hostedAccounts.length === 0}
          onChange={(event) => onHostedKeyChange(event.target.value)}
        >
          {hostedAccounts.length === 0 ? (
            <option value="">{t("account.vault.emptyAll")}</option>
          ) : (
            <>
              <option value="">{t("account.vault.selectHostedPlaceholder")}</option>
              {hostedAccounts.map((entry) => {
                const key = hostedAccountCompositeKey(entry);
                return (
                  <option key={key} value={key}>
                    {formatHostedAccountOptionLabel(entry)}
                  </option>
                );
              })}
            </>
          )}
        </Select>
      )}
    </div>
  );
}
