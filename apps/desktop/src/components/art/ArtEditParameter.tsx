// Streamlined parameter and unified hosted-secret controls for Art editing without nested Panel boxes.
import { Input, Select, Switch, Textarea } from "@neuro/ui";
import { useId } from "react";
import { useUiText } from "../../i18n/index.ts";
import type { LoomArtManagementParameter } from "../../services/loomApi";
import { UnifiedSecretField } from "../account/UnifiedSecretField";
import type { useArtEditDialogController } from "./useArtEditDialogController";

type EditorController = ReturnType<typeof useArtEditDialogController>;
type ParameterProps = { parameter: LoomArtManagementParameter; controller: EditorController };

function ArtEditLiteralInput({
  parameter,
  value,
  setValue,
  disabled,
  id,
}: {
  parameter: LoomArtManagementParameter;
  value: unknown;
  setValue: (value: unknown) => void;
  disabled: boolean;
  id: string;
}) {
  const { t, tf } = useUiText();
  const options = Array.isArray(parameter.options) ? parameter.options : [];
  if (parameter.parameterType === "boolean") {
    if (!parameter.required) {
      return (
        <Select
          id={id}
          aria-label={parameter.label}
          value={value === "" ? "" : Boolean(value) ? "true" : "false"}
          onChange={(event) => setValue(event.target.value === "" ? "" : event.target.value === "true")}
          disabled={disabled}
        >
          <option value="">{t("art.edit.param.useDefault")}</option>
          <option value="true">{t("art.action.enable")}</option>
          <option value="false">{t("art.action.disable")}</option>
        </Select>
      );
    }
    return (
      <Switch
        id={id}
        aria-label={parameter.label}
        checked={Boolean(value)}
        onChange={(event) => setValue(event.target.checked)}
        disabled={disabled}
        label={t("art.action.enable")}
      />
    );
  }
  if (parameter.parameterType === "enum" || options.length) {
    return (
      <Select
        id={id}
        aria-label={parameter.label}
        value={String(value ?? "")}
        onChange={(event) => setValue(event.target.value)}
        disabled={disabled}
        required={parameter.required}
      >
        {!parameter.required ? <option value="">{t("art.edit.param.useDefault")}</option> : null}
        {options.map((option, index) => {
          const optionValue =
            typeof option === "object" && option !== null && "value" in option
              ? String((option as { value: unknown }).value)
              : String(option);
          const optionLabel =
            typeof option === "object" && option !== null && "label" in option
              ? String((option as { label: unknown }).label)
              : optionValue;
          return (
            <option key={`${parameter.id}-${index}-${optionValue}`} value={optionValue}>
              {optionLabel}
            </option>
          );
        })}
      </Select>
    );
  }
  if (parameter.parameterType === "json") {
    return (
      <Textarea
        id={id}
        aria-label={parameter.label}
        className="art-edit-dialog__json"
        value={String(value ?? "")}
        onChange={(event) => setValue(event.target.value)}
        disabled={disabled}
        required={parameter.required}
      />
    );
  }
  const numericInput = parameter.parameterType === "number" || parameter.parameterType === "integer";
  return (
    <Input
      id={id}
      aria-label={parameter.label}
      className={numericInput ? "art-edit-dialog__numeric" : undefined}
      type={numericInput ? "number" : "text"}
      inputMode={numericInput ? (parameter.parameterType === "integer" ? "numeric" : "decimal") : undefined}
      value={typeof value === "string" || typeof value === "number" ? value : ""}
      min={typeof parameter.minimum === "number" ? parameter.minimum : undefined}
      max={typeof parameter.maximum === "number" ? parameter.maximum : undefined}
      step={typeof parameter.step === "number" ? parameter.step : parameter.parameterType === "integer" ? 1 : undefined}
      placeholder={
        !parameter.required && parameter.default !== undefined
          ? tf("art.edit.param.defaultPlaceholder", { value: String(parameter.default) })
          : undefined
      }
      onChange={(event) =>
        setValue(numericInput ? (event.target.value === "" ? "" : Number(event.target.value)) : event.target.value)
      }
      disabled={disabled}
      required={parameter.required}
    />
  );
}

export function ArtEditParameter({ parameter, controller }: ParameterProps) {
  const { parameterValues, setParameterValues, useGlobalValues, setUseGlobalValues, busy } = controller;
  const id = useId();
  const value = parameterValues[parameter.id];
  const usingLegacyGlobal = Boolean(useGlobalValues[parameter.id]);
  const setValue = (next: unknown) => {
    if (usingLegacyGlobal) {
      setUseGlobalValues((current) => ({ ...current, [parameter.id]: false }));
    }
    setParameterValues((current) => ({ ...current, [parameter.id]: next }));
  };

  return (
    <div className="art-edit-dialog__parameter" data-parameter-id={parameter.id}>
      <label className="art-edit-dialog__param-label" htmlFor={id}>
        {parameter.label}
      </label>
      <ArtEditLiteralInput id={id} parameter={parameter} value={value} setValue={setValue} disabled={busy} />
    </div>
  );
}

export function ArtEditSecretParameter({ parameter, controller }: ParameterProps) {
  const { tf } = useUiText();
  const { secretDrafts, setSecretDrafts, hostedSelections, setHostedSelections, hostedAccounts, busy } = controller;
  const id = useId();
  const draft = secretDrafts[parameter.id] ?? { useGlobal: false, credential: "", storedCredential: "", value: "" };
  const selection = hostedSelections[parameter.id] ?? { mode: "direct", hostedKey: "" };
  const saved = Boolean(draft.storedCredential || draft.credential);

  return (
    <div className="art-edit-dialog__secret-item" data-parameter-id={parameter.id}>
      <UnifiedSecretField
        id={id}
        label={parameter.label}
        ariaLabel={tf("art.edit.param.defaultSecretAria", { label: parameter.label })}
        mode={selection.mode}
        value={draft.value}
        selectedHostedKey={selection.hostedKey}
        hostedAccounts={hostedAccounts}
        saved={saved}
        disabled={busy}
        onModeChange={(mode) =>
          setHostedSelections((current) => ({
            ...current,
            [parameter.id]: { mode, hostedKey: current[parameter.id]?.hostedKey ?? "" },
          }))
        }
        onValueChange={(value) =>
          setSecretDrafts((current) => ({
            ...current,
            [parameter.id]: { ...(current[parameter.id] ?? draft), useGlobal: false, value },
          }))
        }
        onHostedKeyChange={(hostedKey) =>
          setHostedSelections((current) => ({
            ...current,
            [parameter.id]: { mode: "hosted", hostedKey },
          }))
        }
      />
    </div>
  );
}
