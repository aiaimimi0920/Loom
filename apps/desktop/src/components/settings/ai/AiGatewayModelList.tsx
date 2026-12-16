import { Badge, Button, Input } from "@neuro/ui";
import { useMemo, useState } from "react";
import { useUiText } from "../../../i18n/index.ts";

interface Props {
  models: string[];
  defaultModel?: string;
  imageModel: string;
  disabled: boolean;
  canSetDefault: boolean;
  canSetImage: boolean;
  configured: boolean;
  onAdd: (value: string) => void;
  onDefault: (value: string) => void;
  onImage: (value: string) => void;
  onTest: (value: string) => void;
  onDelete: (value: string) => void;
}

export function AiGatewayModelList({
  models, defaultModel, imageModel, disabled, canSetDefault, canSetImage, configured,
  onAdd, onDefault, onImage, onTest, onDelete,
}: Props) {
  const { t } = useUiText();
  const [query, setQuery] = useState("");
  const [newModel, setNewModel] = useState("");
  const candidate = newModel.trim();
  const canAdd = !disabled && candidate && !/\p{Cc}/u.test(candidate)
    && !models.includes(candidate) && models.length < 1024;
  const add = () => {
    if (!canAdd) return;
    onAdd(candidate);
    setNewModel("");
  };
  const visible = useMemo(() => {
    const filter = query.trim().toLowerCase();
    return (filter ? models.filter((id) => id.toLowerCase().includes(filter)) : models).slice(0, 1024);
  }, [models, query]);

  return (
    <div className="ai-section">
      <div className="ai-catalog__header">
        <h4>{t("settings.ai.gatewayModelsTitle")} ({models.length})</h4>
        <div className="ai-inline-field-actions">
          {models.length > 8 || query ? (
            <Input className="ai-catalog__search" value={query} maxLength={128}
              placeholder={t("settings.ai.searchPlaceholder")} aria-label={t("settings.ai.searchPlaceholder")}
              onChange={(event) => setQuery(event.currentTarget.value)} />
          ) : null}
          <Input className="ai-catalog__search" value={newModel} maxLength={256} disabled={disabled}
            placeholder={t("settings.ai.addModelPlaceholder")} aria-label={t("settings.ai.addModelPlaceholder")}
            onChange={(event) => setNewModel(event.currentTarget.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                event.preventDefault();
                add();
              }
            }} />
          <Button compact type="button" disabled={!canAdd} onClick={add}>{t("settings.ai.addModelAction")}</Button>
        </div>
      </div>
      {visible.length ? (
        <div className="ai-installed-list ai-installed-list--scroll">
          {visible.map((item) => {
            const isDefault = item === defaultModel;
            const isImage = item === imageModel;
            return (
              <div className="ai-installed-row" key={item} data-default={isDefault} data-image={isImage}>
                <div className="ai-installed-row__main">
                  <strong title={item}>{item}</strong>
                  {isDefault ? <Badge tone="success">{t("settings.ai.defaultBadge")}</Badge> : null}
                  {isImage ? <Badge tone="info">{t("settings.images.badge")}</Badge> : null}
                </div>
                <div className="ai-installed-row__actions">
                  {!isDefault ? (
                    <Button compact type="button" variant="quiet" disabled={disabled || !canSetDefault}
                      onClick={() => onDefault(item)}>{t("settings.ai.setDefault")}</Button>
                  ) : null}
                  {!isImage ? (
                    <Button compact type="button" variant="quiet" disabled={disabled || !canSetImage}
                      onClick={() => onImage(item)}>{t("settings.images.setImage")}</Button>
                  ) : null}
                  {configured ? (
                    <Button compact type="button" variant="quiet" disabled={disabled}
                      onClick={() => onTest(item)}>{t("settings.ai.test")}</Button>
                  ) : null}
                  <Button compact type="button" variant="quiet" className="ai-danger-quiet"
                    disabled={disabled || (isDefault && models.length === 1)}
                    onClick={() => onDelete(item)}>{t("settings.ai.removeAction")}</Button>
                </div>
              </div>
            );
          })}
        </div>
      ) : (
        <p className="ai-section__empty-inline">
          {t(models.length ? "settings.ai.noCatalogMatch" : "settings.ai.gatewayModelsEmpty")}
        </p>
      )}
    </div>
  );
}
