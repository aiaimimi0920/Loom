// Otter -> General settings panel aligned with Loom -> General, plus Full-screen Do Not Disturb.
import { Select, Switch } from "@neuro/ui";
import { isTauri } from "@tauri-apps/api/core";
import { OtterWatermarkSettings } from "./OtterWatermarkSettings";
import "./otterWatermark.css";
import { DISPLAY_LANGUAGES, displayLanguageName, useUiText } from "../../i18n/index.ts";
import type { FullscreenDndMode, useOtterTargetSettings } from "./useOtterTargetSettings";

export function OtterGeneralSettingsPanel({
  targetState,
  baseUrl,
  online,
}: {
  targetState: ReturnType<typeof useOtterTargetSettings>;
  baseUrl: string;
  online: boolean;
}) {
  const { t, tf } = useUiText();
  const {
    busy,
    currentLanguage,
    currentTheme,
    currentCloseToTray,
    currentDnd,
    changeLanguage,
    changeTheme,
    changeCloseToTray,
    changeFullscreenDnd,
  } = targetState;
  const id = targetState.otterTarget;
  const device = targetState.devices.find((item) => item.id === id);
  const duplicate = targetState.devices.some((item) => item.id !== id && item.name === device?.name);

  return (
    <section
      className="settings-general-panel"
      aria-label={tf("settings.general.panelAria", { appName: "Otter" })}
      aria-busy={busy}
    >
      <div className="settings-network-row" data-setting-id="otter-language" tabIndex={-1}>
        <div className="settings-network-row__label">
          <strong>{t("settings.general.languageTitle")}</strong>
        </div>
        <Select
          className="settings-network-row__control"
          aria-label={tf("settings.general.languageAria", { appName: "Otter" })}
          value={currentLanguage}
          disabled={busy}
          onChange={(event) => void changeLanguage(event.target.value)}
        >
          {DISPLAY_LANGUAGES.map((lang) => (
            <option key={lang} value={lang}>
              {displayLanguageName(lang)}
            </option>
          ))}
        </Select>
      </div>

      <div className="settings-network-row" data-setting-id="otter-theme" tabIndex={-1}>
        <div className="settings-network-row__label">
          <strong>{t("settings.general.themeTitle")}</strong>
        </div>
        <Select
          className="settings-network-row__control"
          aria-label={tf("settings.general.themeAria", { appName: "Otter" })}
          value={currentTheme}
          onChange={(event) => changeTheme(event.target.value)}
        >
          <option value="system">{t("settings.general.themeSystem")}</option>
          <option value="dark">{t("settings.general.themeDark")}</option>
          <option value="light">{t("settings.general.themeLight")}</option>
        </Select>
      </div>

      <div className="settings-network-row">
        <div className="settings-network-row__label">
          <strong>{t("settings.general.closeToTrayTitle")}</strong>
        </div>
        <Switch
          className="settings-general-toggle"
          aria-label={tf("settings.general.closeToTrayAria", { appName: "Otter" })}
          checked={currentCloseToTray}
          onChange={(event) => changeCloseToTray(event.target.checked)}
        />
      </div>

      <div className="settings-network-row" data-setting-id="otter-dnd" tabIndex={-1}>
        <div className="settings-network-row__label">
          <strong>{t("settings.otterGeneral.fullscreenDndTitle")}</strong>
        </div>
        <Select
          className="settings-network-row__control"
          aria-label={t("settings.otterGeneral.fullscreenDndTitle")}
          value={currentDnd}
          disabled={busy}
          onChange={(event) => void changeFullscreenDnd(event.target.value as FullscreenDndMode)}
        >
          <option value="games">{t("settings.builtin.games")}</option>
          <option value="all">{t("settings.builtin.all")}</option>
          <option value="off">{t("settings.otterGeneral.dndOff")}</option>
        </Select>
      </div>
      {id === "all"
        ? typeof window !== "undefined" && isTauri() && <OtterWatermarkSettings key="local" />
        : <OtterWatermarkSettings
            key={JSON.stringify([baseUrl, id, online])}
            target={{ id, name: device ? duplicate ? `${device.name} (${id})` : device.name : id, baseUrl, online }}
          />}
    </section>
  );
}
