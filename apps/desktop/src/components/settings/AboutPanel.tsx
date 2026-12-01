// Renders concise 3-row product version, runtime log, and repository links for Loom and Otter.
import { Button, Select } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { LoomMark } from "../app/appShell";
import { ApplicationDiagnosticsInfo, SettingsAppId } from "./settingsModel";

export function ApplicationAboutMark({ app }: { app: SettingsAppId }) {
  if (app === "loom") {
    return <LoomMark />;
  }
  return (
    <svg className="about-panel__otter-mark" viewBox="0 0 1024 1024" aria-hidden="true">
      <g fill="none" strokeLinecap="round" strokeLinejoin="round">
        <path d="M250 394V250h144" stroke="var(--loom-brand-primary)" strokeWidth="72" />
        <path d="M774 394V250H630" stroke="var(--loom-brand-primary)" strokeWidth="72" />
        <path d="M250 630v144h144" stroke="var(--loom-brand-primary)" strokeWidth="72" />
        <path d="M774 630v144H630" stroke="var(--loom-brand-secondary)" strokeWidth="72" />
      </g>
    </svg>
  );
}

export function AboutPanel({
  app,
  diagnostics,
  logLevel,
  onLogLevelChange,
  onCheckUpdate,
  onOpenLog,
  onOpenRepository,
}: {
  app: SettingsAppId;
  diagnostics: ApplicationDiagnosticsInfo;
  logLevel: string;
  onLogLevelChange: (value: string) => void;
  onCheckUpdate: () => void;
  onOpenLog: (target: "directory" | "file") => void;
  onOpenRepository: (url: string) => void;
}) {
  const { t, tf } = useUiText();
  const normalizedLogLevel = logLevel === "debug" ? "debug" : "info";

  return (
    <section
      className="about-panel"
      data-setting-id={app === "loom" ? "loom-about" : "otter-about"}
      tabIndex={-1}
      aria-label={diagnostics.appName}
    >
      <div className="about-panel__group">
        <div className="settings-network-row">
          <div className="about-panel__inline-title">
            <strong>{t("settings.about.version")}</strong>
            <code className="about-panel__version-code">{diagnostics.version}</code>
            {diagnostics.commitShort ? (
              <span className="about-panel__commit" title={t("settings.about.commitTitle")}>
                {diagnostics.commitShort.slice(0, 6)}
              </span>
            ) : null}
          </div>
          <div className="settings-network-row__actions">
            <Button compact onClick={onCheckUpdate}>
              {t("settings.about.checkUpdateBtn")}
            </Button>
          </div>
        </div>

        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{t("settings.about.runtimeLog")}</strong>
          </div>
          <div className="settings-network-row__actions">
            <Select
              className="about-panel__log-level"
              aria-label={tf("settings.about.logLevelAria", { appName: diagnostics.appName })}
              value={normalizedLogLevel}
              onChange={(event) => onLogLevelChange(event.target.value)}
            >
              <option value="info">{t("settings.about.logStandard")}</option>
              <option value="debug">{t("settings.about.logDebug")}</option>
            </Select>
            <Button
              compact
              disabled={!diagnostics.logDir && !diagnostics.logFileExists}
              onClick={() => onOpenLog("directory")}
            >
              {t("settings.about.openLogDir")}
            </Button>
          </div>
        </div>

        {diagnostics.repositoryUrl ? (
          <div className="settings-network-row">
            <div className="settings-network-row__label">
              <strong>{t("settings.about.openSourceRepo")}</strong>
            </div>
            <div className="settings-network-row__actions">
              <Button
                compact
                className="about-panel__repository-link"
                title={tf("settings.about.openRepositoryTitle", { url: diagnostics.repositoryUrl })}
                onClick={() => onOpenRepository(diagnostics.repositoryUrl!)}
              >
                {t("settings.about.githubBtn")}
              </Button>
            </div>
          </div>
        ) : null}
      </div>
    </section>
  );
}
