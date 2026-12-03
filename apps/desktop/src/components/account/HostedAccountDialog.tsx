// Scalable Master-Detail modal for adding or editing preset & custom third-party hosted accounts.
import { useEffect, useMemo, useState } from "react";
import {
  Button,
  Dialog,
  Input,
  NavigationItem,
  Notice,
  Select,
  Tab,
  TabList,
  TabsRoot,
  Textarea,
} from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type {
  HostedAccountSource,
  HostedAccountSummary,
  HostedAccountUpsertPayload,
} from "../../services/hostedAccounts";
import {
  CUSTOM_MODE_FIELDS,
  type CustomThreeMode,
  findPlatformPreset,
  PLATFORM_GROUPS,
  PLATFORM_PRESETS,
  type PlatformFieldSpec,
} from "./platformCatalog";
import { PlatformIcon } from "./platformIcons";

export function HostedAccountDialog({
  open,
  signedIn,
  busy,
  error,
  editingEntry,
  editingSecrets,
  onClose,
  onSave,
}: {
  open: boolean;
  signedIn: boolean;
  busy: boolean;
  error: string;
  editingEntry: HostedAccountSummary | null;
  editingSecrets: Record<string, string> | null;
  onClose: () => void;
  onSave: (payload: HostedAccountUpsertPayload) => Promise<boolean>;
}) {
  const { t } = useUiText();
  const [platformSearch, setPlatformSearch] = useState("");
  const [selectedPlatform, setSelectedPlatform] = useState<string>("feishu");
  const [customMode, setCustomMode] = useState<CustomThreeMode>("password");
  const [customPlatformName, setCustomPlatformName] = useState("");
  const [endpointUrl, setEndpointUrl] = useState("https://open.feishu.cn");
  const [label, setLabel] = useState("");
  const [storageSource, setStorageSource] = useState<HostedAccountSource>("local");
  const [fieldValues, setFieldValues] = useState<Record<string, string>>({});
  const [localValidationError, setLocalValidationError] = useState("");

  useEffect(() => {
    if (!open) return;
    setPlatformSearch("");
    setLocalValidationError("");
    if (editingEntry) {
      const preset = findPlatformPreset(editingEntry.platform);
      setSelectedPlatform(preset ? preset.id : "custom");
      if (!preset) {
        setCustomPlatformName(editingEntry.platformName);
        setCustomMode(
          editingEntry.authMode === "api_key" || editingEntry.authMode === "cookie"
            ? editingEntry.authMode
            : "password",
        );
      } else {
        setCustomPlatformName("");
      }
      setEndpointUrl(editingEntry.endpointUrl || preset?.defaultEndpointUrl || "");
      setLabel(editingEntry.label === editingEntry.platformName ? "" : editingEntry.label);
      setStorageSource(editingEntry.source);
      setFieldValues(editingSecrets ? { ...editingSecrets } : {});
      return;
    }
    const defaultPreset = PLATFORM_PRESETS[0];
    setSelectedPlatform(defaultPreset.id);
    setCustomMode("password");
    setCustomPlatformName("");
    setEndpointUrl(defaultPreset.defaultEndpointUrl);
    setLabel("");
    setStorageSource(signedIn ? "cloud" : "local");
    setFieldValues({});
  }, [editingEntry, editingSecrets, open, signedIn]);

  const selectPreset = (platformId: string) => {
    setLocalValidationError("");
    setSelectedPlatform(platformId);
    if (platformId === "custom") {
      if (!editingEntry) setEndpointUrl("");
      return;
    }
    const preset = findPlatformPreset(platformId);
    if (preset && !editingEntry) {
      setEndpointUrl(preset.defaultEndpointUrl);
    }
  };

  const activePreset = selectedPlatform === "custom" ? undefined : findPlatformPreset(selectedPlatform);
  const activeFields: readonly PlatformFieldSpec[] = activePreset
    ? activePreset.fields
    : CUSTOM_MODE_FIELDS[customMode];

  const groupedPresets = useMemo(() => {
    const keyword = platformSearch.trim().toLowerCase();
    return PLATFORM_GROUPS.map((group) => {
      const items = PLATFORM_PRESETS.filter((preset) => {
        if (preset.group !== group.id) return false;
        if (!keyword) return true;
        const localized = t(preset.nameKey).toLowerCase();
        return (
          localized.includes(keyword) ||
          preset.id.includes(keyword) ||
          preset.keywords.some((kw) => kw.includes(keyword))
        );
      });
      return { group, items };
    }).filter((entry) => entry.items.length > 0);
  }, [platformSearch, t]);

  const updateField = (key: string, value: string) => {
    setLocalValidationError("");
    setFieldValues((current) => ({ ...current, [key]: value }));
  };

  const handleSubmit = async () => {
    const resolvedPlatformName = activePreset ? t(activePreset.nameKey) : customPlatformName.trim();
    if (!resolvedPlatformName) {
      setLocalValidationError(t("account.vault.error.invalidInput"));
      return;
    }
    const resolvedLabel = label.trim() || resolvedPlatformName;
    const secrets: Record<string, string> = {};
    for (const spec of activeFields) {
      const raw = (fieldValues[spec.key] ?? "").trim();
      if (spec.required && !raw && !editingEntry) {
        setLocalValidationError(t("account.vault.error.invalidInput"));
        return;
      }
      if (raw) {
        secrets[spec.key] = raw;
      }
    }
    if (!editingEntry && Object.keys(secrets).length === 0) {
      setLocalValidationError(t("account.vault.error.invalidInput"));
      return;
    }
    await onSave({
      id: editingEntry?.id,
      source: editingEntry ? editingEntry.source : signedIn ? storageSource : "local",
      platform: activePreset ? activePreset.id : "custom",
      platformName: resolvedPlatformName,
      label: resolvedLabel,
      authMode: activePreset ? activePreset.authMode : customMode,
      aiPolicy: editingEntry?.aiPolicy ?? "allow",
      endpointUrl: endpointUrl.trim(),
      ...(Object.keys(secrets).length > 0 ? { secrets } : {}),
    });
  };

  const effectiveError = localValidationError || error;

  return (
    <Dialog
      open={open}
      busy={busy}
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !busy) onClose();
      }}
      title={editingEntry ? t("account.vault.dialog.editTitle") : t("account.vault.dialog.addTitle")}
      className="hosted-vault-dialog"
    >
      <div className="hosted-vault-dialog__split">
        <aside className="hosted-vault-dialog__sidebar" aria-label={t("account.vault.dialog.platformDirectoryAria")}>
          <div className="hosted-vault-dialog__search">
            <Input
              aria-label={t("account.vault.dialog.platformSearch")}
              placeholder={t("account.vault.dialog.platformSearch")}
              value={platformSearch}
              onChange={(event) => setPlatformSearch(event.target.value)}
            />
          </div>
          <div className="hosted-vault-dialog__directory">
            {groupedPresets.length === 0 ? (
              <p className="hosted-vault-dialog__empty-dir">{t("account.vault.dialog.noPlatformMatch")}</p>
            ) : (
              groupedPresets.map(({ group, items }) => (
                <div key={group.id} className="hosted-vault-dialog__group">
                  <span className="hosted-vault-dialog__group-title">{t(group.labelKey)}</span>
                  {items.map((preset) => (
                    <NavigationItem
                      key={preset.id}
                      className="hosted-vault-dialog__platform-item"
                      active={selectedPlatform === preset.id}
                      onClick={() => selectPreset(preset.id)}
                    >
                      <span className="hosted-vault-dialog__platform-icon">
                        <PlatformIcon platform={preset.id} />
                      </span>
                      <span className="hosted-vault-dialog__platform-name">{t(preset.nameKey)}</span>
                    </NavigationItem>
                  ))}
                </div>
              ))
            )}
          </div>
          <div className="hosted-vault-dialog__custom-pin">
            <NavigationItem
              className="hosted-vault-dialog__platform-item hosted-vault-dialog__platform-item--custom"
              active={selectedPlatform === "custom"}
              onClick={() => selectPreset("custom")}
            >
              <span className="hosted-vault-dialog__platform-icon">
                <PlatformIcon platform="custom" />
              </span>
              <span className="hosted-vault-dialog__platform-name">{t("account.vault.dialog.customPlatformBtn")}</span>
            </NavigationItem>
          </div>
        </aside>

        <div className="hosted-vault-dialog__detail">
          <div className="hosted-vault-dialog__platform-banner">
            <span className="hosted-vault-dialog__banner-icon">
              <PlatformIcon platform={selectedPlatform} />
            </span>
            <strong>
              {activePreset
                ? t(activePreset.nameKey)
                : customPlatformName.trim() || t("account.vault.platform.custom")}
            </strong>
          </div>

          {selectedPlatform === "custom" ? (
            <>
              <TabsRoot
                value={customMode}
                onValueChange={(value) => setCustomMode(value as CustomThreeMode)}
              >
                <TabList className="hosted-vault-mode-tabs" label={t("account.vault.dialog.customModeAria")}>
                  <Tab value="password" onClick={() => setCustomMode("password")}>
                    <span>{t("account.vault.modePassword")}</span>
                  </Tab>
                  <Tab value="api_key" onClick={() => setCustomMode("api_key")}>
                    <span>{t("account.vault.modeApiKey")}</span>
                  </Tab>
                  <Tab value="cookie" onClick={() => setCustomMode("cookie")}>
                    <span>{t("account.vault.modeCookie")}</span>
                  </Tab>
                </TabList>
              </TabsRoot>
              <div className="hosted-vault-dialog__row-2col">
                <label className="hosted-vault-field">
                  <span>{t("account.vault.dialog.customNameField")}</span>
                  <Input
                    value={customPlatformName}
                    maxLength={80}
                    onChange={(event) => setCustomPlatformName(event.target.value)}
                  />
                </label>
                <label className="hosted-vault-field">
                  <span>{t("account.vault.dialog.endpointField")}</span>
                  <Input
                    value={endpointUrl}
                    maxLength={512}
                    placeholder="https://"
                    onChange={(event) => setEndpointUrl(event.target.value)}
                  />
                </label>
              </div>
            </>
          ) : null}

          {activeFields.map((field) => (
            <label key={field.key} className="hosted-vault-field">
              <span>{t(field.labelKey)}</span>
              {field.multiline ? (
                <Textarea
                  rows={2}
                  value={fieldValues[field.key] ?? ""}
                  placeholder={
                    editingEntry && field.secret
                      ? t("account.vault.dialog.keepExistingSecretPlaceholder")
                      : undefined
                  }
                  onChange={(event) => updateField(field.key, event.target.value)}
                />
              ) : (
                <Input
                  type={field.secret ? "password" : "text"}
                  value={fieldValues[field.key] ?? ""}
                  placeholder={
                    editingEntry && field.secret
                      ? t("account.vault.dialog.keepExistingSecretPlaceholder")
                      : undefined
                  }
                  onChange={(event) => updateField(field.key, event.target.value)}
                />
              )}
            </label>
          ))}

          <div className={signedIn && !editingEntry ? "hosted-vault-dialog__row-2col" : undefined}>
            <label className="hosted-vault-field">
              <span>{t("account.vault.dialog.labelField")}</span>
              <Input
                value={label}
                maxLength={120}
                onChange={(event) => setLabel(event.target.value)}
              />
            </label>
            {signedIn && !editingEntry ? (
              <label className="hosted-vault-field">
                <span>{t("account.vault.dialog.storageField")}</span>
                <Select
                  aria-label={t("account.vault.dialog.storageField")}
                  value={storageSource}
                  onChange={(event) => setStorageSource(event.target.value as HostedAccountSource)}
                >
                  <option value="cloud">{t("account.vault.dialog.storageCloud")}</option>
                  <option value="local">{t("account.vault.dialog.storageLocal")}</option>
                </Select>
              </label>
            ) : null}
          </div>

          {effectiveError ? <Notice tone="danger">{effectiveError}</Notice> : null}
        </div>
      </div>
      <div className="n-dialog-actions hosted-vault-dialog__footer">
        <Button compact disabled={busy} onClick={onClose}>
          {t("account.naccount.cancelAuth")}
        </Button>
        <Button compact variant="primary" loading={busy} disabled={busy} onClick={() => void handleSubmit()}>
          {t("account.vault.dialog.save")}
        </Button>
      </div>
    </Dialog>
  );
}
