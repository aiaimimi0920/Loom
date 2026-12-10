// De-boxed, streamlined Art settings & unified secret editor dialog.
import { Button, Dialog, Disclosure, Field, Input, Notice, Select, Switch } from "@neuro/ui";
import { useRef } from "react";
import { useUiText } from "../../i18n/index.ts";
import { declaresOtterExecution } from "../../services/loomApi/localArtConsent";
import { ArtEditParameter, ArtEditSecretParameter } from "./ArtEditParameter";
import { ArtOtterConsent } from "./ArtOtterConsent";
import type { ArtEditDialogProps } from "./artEditModel";
import { useArtEditDialogController } from "./useArtEditDialogController";

export function ArtEditDialog(props: ArtEditDialogProps) {
  const { tool, management, loading, busyAction, onClose } = props;
  const { t } = useUiText();
  const controller = useArtEditDialogController(props);
  const {
    name,
    setName,
    description,
    setDescription,
    autoUpdate,
    setAutoUpdate,
    targetVersion,
    setTargetVersion,
    busy,
    visibleError,
    requiredParameters,
    optionalParameters,
    secretParameters,
    submit,
  } = controller;
  const nameInputRef = useRef<HTMLInputElement | null>(null);
  if (!tool) return null;

  const showVersionPicker =
    management !== null &&
    (management.updateAvailable || (management.availableVersions?.length ?? 0) > 1);

  return (
    <Dialog
      open
      title={management ? `${name || tool.name || tool.id} · v${management.currentVersion}` : t("art.action.edit")}
      closeLabel={t("art.edit.closeAria")}
      busy={busy}
      className="art-edit-dialog"
      initialFocusRef={nameInputRef}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <form
        className="art-edit-dialog__form"
        onSubmit={(event) => {
          event.preventDefault();
          void submit("save");
        }}
      >
        <div className="art-edit-dialog__scroll">
          {visibleError ? (
            <Notice tone="danger" role="alert">
              {visibleError}
            </Notice>
          ) : null}
          {loading || !management ? <Notice role="status">{t("art.common.loading")}</Notice> : null}

          {management ? (
            <>
              {!management.locallyAuthored || showVersionPicker ? (
                <div className="art-edit-dialog__version-strip">
                  {!management.locallyAuthored ? (
                    <Switch
                      aria-label={t("art.edit.autoUpdate")}
                      label={t("art.edit.autoUpdate")}
                      checked={autoUpdate}
                      onChange={(event) => setAutoUpdate(event.target.checked)}
                      disabled={busy}
                    />
                  ) : null}
                  {showVersionPicker ? (
                    <div className="art-edit-dialog__version-action">
                      <Select
                        compact
                        aria-label={t("art.edit.targetVersionAria")}
                        value={targetVersion}
                        onChange={(event) => setTargetVersion(event.target.value)}
                        disabled={busy}
                      >
                        {management.availableVersions.map((version) => (
                          <option key={version} value={version}>
                            v{version}
                          </option>
                        ))}
                      </Select>
                      <Button
                        compact
                        variant="secondary"
                        type="button"
                        loading={busyAction === "update"}
                        disabled={busy || !targetVersion || targetVersion === management.currentVersion}
                        onClick={() => void submit("update")}
                      >
                        {t("art.action.update")}
                      </Button>
                    </div>
                  ) : null}
                </div>
              ) : null}

              {management.canEditIdentity ? (
                <div className="art-edit-dialog__identity-grid">
                  <Field label={t("art.edit.field.name")}>
                    <Input
                      ref={nameInputRef}
                      aria-label={t("art.edit.field.name")}
                      value={name}
                      onChange={(event) => setName(event.target.value)}
                      disabled={busy}
                      required
                    />
                  </Field>
                  <Field label={t("art.edit.field.description")}>
                    <Input
                      aria-label={t("art.edit.field.description")}
                      value={description}
                      onChange={(event) => setDescription(event.target.value)}
                      disabled={busy}
                    />
                  </Field>
                </div>
              ) : null}

              {requiredParameters.length ? (
                <div className="art-edit-dialog__fields">
                  {requiredParameters.map((parameter) => (
                    <ArtEditParameter key={parameter.id} parameter={parameter} controller={controller} />
                  ))}
                </div>
              ) : null}

              {secretParameters.length ? (
                <div className="art-edit-dialog__secret-list">
                  {secretParameters.map((parameter) => (
                    <ArtEditSecretParameter key={parameter.id} parameter={parameter} controller={controller} />
                  ))}
                </div>
              ) : null}

              {props.baseUrl && declaresOtterExecution(tool.metadata) ? (
                <ArtOtterConsent
                  key={`${props.baseUrl}:${management.artId}:${management.installedVersions.find((v) => v.active)?.digest}`}
                  baseUrl={props.baseUrl}
                  artId={management.artId}
                  disabled={busy}
                />
              ) : null}

              {optionalParameters.length ? (
                <Disclosure
                  className="art-edit-dialog__optional"
                  title={<span aria-label={t("art.edit.section.optionalAria")}>{t("art.edit.more")}</span>}
                >
                  <div className="art-edit-dialog__fields art-edit-dialog__fields--optional">
                    {optionalParameters.map((parameter) => (
                      <ArtEditParameter key={parameter.id} parameter={parameter} controller={controller} />
                    ))}
                  </div>
                </Disclosure>
              ) : null}
            </>
          ) : null}
        </div>
        <div className="art-edit-dialog__actions">
          <Button variant="quiet" type="button" onClick={onClose} disabled={busy}>
            {t("art.action.cancel")}
          </Button>
          <Button
            variant="primary"
            type="submit"
            loading={busyAction === "save"}
            disabled={loading || !management || busy || (management.canEditIdentity && !name.trim())}
          >
            {t("art.action.save")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
