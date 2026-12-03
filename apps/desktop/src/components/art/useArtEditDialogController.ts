// Owns editor hydration, per-parameter drafts, hosted-account secret resolution, and atomic save/update submission.
import { useEffect, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import { artDisplayIdentity } from "../../services/artHubUi";
import type { SecretInputSourceMode } from "../account/UnifiedSecretField";
import { useHostedSecretOptions } from "../account/useHostedSecretOptions";
import { buildArtEditSettings, type ArtEditDialogProps, type ArtSecretDraft } from "./artEditModel";

export interface HostedSecretSelection {
  mode: SecretInputSourceMode;
  hostedKey: string;
}

export function useArtEditDialogController({
  baseUrl = "",
  tool,
  management,
  busyAction,
  error,
  onSave,
  onUpdate,
}: ArtEditDialogProps) {
  const { t, language } = useUiText();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [autoUpdate, setAutoUpdate] = useState(true);
  const [targetVersion, setTargetVersion] = useState("");
  const [parameterValues, setParameterValues] = useState<Record<string, unknown>>({});
  const [valueBindings, setValueBindings] = useState<Record<string, string>>({});
  const [useGlobalValues, setUseGlobalValues] = useState<Record<string, boolean>>({});
  const [secretDrafts, setSecretDrafts] = useState<Record<string, ArtSecretDraft>>({});
  const [hostedSelections, setHostedSelections] = useState<Record<string, HostedSecretSelection>>({});
  const [resolvingHosted, setResolvingHosted] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const { hostedAccounts, resolveHostedSecret } = useHostedSecretOptions(baseUrl, Boolean(tool));
  const busy = busyAction !== null || resolvingHosted;

  useEffect(() => {
    if (!management) return;
    setName(management.name || tool?.name || "");
    setDescription(management.description || tool?.description || "");
    setAutoUpdate(management.autoUpdate !== false);
    setTargetVersion(management.highestVersion || management.currentVersion);
    setParameterValues(
      Object.fromEntries(
        management.parameters
          .filter((parameter) => !parameter.secret)
          .map((parameter) => {
            const hasSavedValue = Object.prototype.hasOwnProperty.call(management.defaults, parameter.id);
            const value = hasSavedValue
              ? management.defaults[parameter.id]
              : parameter.required
                ? parameter.default
                : "";
            return [
              parameter.id,
              parameter.parameterType === "json" && value !== undefined && value !== ""
                ? JSON.stringify(value, null, 2)
                : (value ?? (parameter.required && parameter.parameterType === "boolean" ? false : "")),
            ];
          }),
      ),
    );
    setValueBindings({ ...management.valueBindings });
    setUseGlobalValues(
      Object.fromEntries(
        management.parameters
          .filter((parameter) => !parameter.secret)
          .map((parameter) => [parameter.id, Boolean(management.valueBindings[parameter.id])]),
      ),
    );
    const credentialsByName = new Map(
      management.availableCredentials.map((credential) => [credential.name, credential]),
    );
    setSecretDrafts(
      Object.fromEntries(
        management.parameters
          .filter((parameter) => parameter.secret)
          .map((parameter) => {
            const binding = management.credentialBindings[parameter.id] || "";
            const summary = credentialsByName.get(binding);
            const storedCredential =
              summary?.scope.artId === management.artId || binding.startsWith("loom-art-secret-") ? binding : "";
            return [
              parameter.id,
              {
                useGlobal: Boolean(binding && !storedCredential),
                credential: binding && !storedCredential ? binding : "",
                storedCredential,
                value: "",
              } satisfies ArtSecretDraft,
            ];
          }),
      ),
    );
    setHostedSelections({});
    setFormError(null);
  }, [management, tool]);

  const identity = tool ? artDisplayIdentity(tool, management?.artId, language) : null;
  const requiredParameters =
    management?.parameters.filter((parameter) => parameter.required && !parameter.secret) ?? [];
  const optionalParameters =
    management?.parameters.filter((parameter) => !parameter.required && !parameter.secret) ?? [];
  const secretParameters = management?.parameters.filter((parameter) => parameter.secret) ?? [];
  const globalCredentials =
    management?.availableCredentials.filter((credential) => !credential.scope.frameworkId && !credential.scope.artId) ??
    [];
  const visibleError = formError || error;

  const submit = async (action: "save" | "update") => {
    setFormError(null);
    setResolvingHosted(true);
    try {
      const effectiveSecretDrafts: Record<string, ArtSecretDraft> = { ...secretDrafts };
      for (const parameter of secretParameters) {
        const sel = hostedSelections[parameter.id];
        if (sel?.mode === "hosted") {
          if (!sel.hostedKey) {
            throw new Error(t("account.vault.error.invalidInput"));
          }
          const resolvedValue = await resolveHostedSecret(sel.hostedKey, parameter.id);
          const base = effectiveSecretDrafts[parameter.id] ?? {
            useGlobal: false,
            credential: "",
            storedCredential: "",
            value: "",
          };
          effectiveSecretDrafts[parameter.id] = {
            ...base,
            useGlobal: false,
            value: resolvedValue,
          };
        }
      }

      const input = buildArtEditSettings(management, globalCredentials, {
        name,
        description,
        autoUpdate,
        parameterValues,
        valueBindings,
        useGlobalValues,
        secretDrafts: effectiveSecretDrafts,
      });
      if (action === "update") {
        await onUpdate(targetVersion, input);
      } else {
        await onSave(input);
      }
    } catch (submitError) {
      setFormError(submitError instanceof Error ? submitError.message : t("art.edit.error.saveFailed"));
    } finally {
      setResolvingHosted(false);
    }
  };

  return {
    name: management?.canEditIdentity ? name : identity?.localizedName || name,
    description: management?.canEditIdentity ? description : identity?.localizedDescription || description,
    autoUpdate,
    targetVersion,
    parameterValues,
    valueBindings,
    useGlobalValues,
    secretDrafts,
    hostedSelections,
    hostedAccounts,
    setName,
    setDescription,
    setAutoUpdate,
    setTargetVersion,
    setParameterValues,
    setValueBindings,
    setUseGlobalValues,
    setSecretDrafts,
    setHostedSelections,
    busy,
    requiredParameters,
    optionalParameters,
    secretParameters,
    globalCredentials,
    visibleError,
    submit,
  };
}
