// Coordinates 2-row Settings header navigation: Row 1 Loom/Otter switcher + search, Row 2 category tabs + Otter target device selector.
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { SearchCombobox, Select, Tab, TabList, TabsRoot } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import {
  matchesSettingsEntry,
  SETTINGS_SEARCH_CATALOG,
  settingsSectionLabelKey,
  settingsSectionsForApp,
} from "./settingsCatalog";
import { type SettingsAppId, type SettingsSectionId } from "./settingsModel";

export interface OtterTargetDeviceOption {
  id: string;
  name: string;
  isLoomHost?: boolean;
}

interface SettingsLocateTarget {
  app: SettingsAppId;
  category: SettingsSectionId;
  id: string;
  sequence: number;
}

interface SettingsNavigationContextValue {
  activeSettingsApp: SettingsAppId;
  activeCategory: SettingsSectionId;
  locked: boolean;
  setLocked: (locked: boolean) => void;
  selectSettingsApp: (app: SettingsAppId) => void;
  selectCategory: (category: SettingsSectionId) => void;
  otterTarget: string;
  setOtterTarget: (target: string) => void;
  otterDevices: readonly OtterTargetDeviceOption[];
  setOtterDevices: (devices: readonly OtterTargetDeviceOption[]) => void;
  target: SettingsLocateTarget | null;
  locate: (app: SettingsAppId, category: SettingsSectionId, id: string) => void;
}

const SettingsNavigationContext = createContext<SettingsNavigationContextValue | null>(null);

export function SettingsNavigationProvider({ children }: { children: ReactNode }) {
  const [activeSettingsApp, setActiveSettingsApp] = useState<SettingsAppId>("loom");
  const [activeCategory, setActiveCategory] = useState<SettingsSectionId>("general");
  const [locked, setLocked] = useState(false);
  const [otterTarget, setOtterTarget] = useState<string>("all");
  const [otterDevices, setOtterDevices] = useState<readonly OtterTargetDeviceOption[]>([]);
  const [target, setTarget] = useState<SettingsLocateTarget | null>(null);

  const selectSettingsApp = useCallback((app: SettingsAppId) => {
    setActiveSettingsApp(app);
    setActiveCategory((current) => {
      const allowed = settingsSectionsForApp(app);
      return allowed.includes(current) ? current : "general";
    });
  }, []);

  const selectCategory = useCallback(
    (category: SettingsSectionId) => {
      const allowed = settingsSectionsForApp(activeSettingsApp);
      if (allowed.includes(category)) {
        setActiveCategory(category);
      }
    },
    [activeSettingsApp],
  );

  const locate = useCallback((app: SettingsAppId, category: SettingsSectionId, id: string) => {
    setActiveSettingsApp(app);
    setActiveCategory(category);
    setTarget((current) => ({ app, category, id, sequence: (current?.sequence ?? 0) + 1 }));
  }, []);

  const value = useMemo<SettingsNavigationContextValue>(
    () => ({
      activeSettingsApp,
      activeCategory,
      locked,
      setLocked,
      selectSettingsApp,
      selectCategory,
      otterTarget,
      setOtterTarget,
      otterDevices,
      setOtterDevices,
      target,
      locate,
    }),
    [
      activeSettingsApp,
      activeCategory,
      locate,
      locked,
      otterDevices,
      otterTarget,
      selectCategory,
      selectSettingsApp,
      target,
    ],
  );

  return (
    <SettingsNavigationContext.Provider value={value}>
      <TabsRoot
        className="loom-settings-navigation-root"
        value={activeCategory}
        onValueChange={(next) => {
          if (!locked) selectCategory(next as SettingsSectionId);
        }}
      >
        {children}
      </TabsRoot>
    </SettingsNavigationContext.Provider>
  );
}

export function useSettingsNavigation() {
  return useContext(SettingsNavigationContext);
}

export function SettingsCategoryTabs() {
  const { t } = useUiText();
  const navigation = useSettingsNavigation();
  if (!navigation) return null;
  const categories = settingsSectionsForApp(navigation.activeSettingsApp);
  return (
    <TabList className="loom-settings-tabs" label={t("settings.page.categoriesAria")}>
      {categories.map((category) => (
        <Tab
          key={category}
          value={category}
          aria-current={navigation.activeCategory === category ? "page" : undefined}
          disabled={navigation.locked && navigation.activeCategory !== category}
          onClick={() => {
            if (!navigation.locked) navigation.selectCategory(category);
          }}
        >
          <span>{t(settingsSectionLabelKey(category))}</span>
        </Tab>
      ))}
    </TabList>
  );
}

export function SettingsSubheaderBar() {
  const { t, tf } = useUiText();
  const navigation = useSettingsNavigation();
  if (!navigation) return null;
  const missingTarget = navigation.otterTarget !== "all"
    && !navigation.otterDevices.some((dev) => dev.id === navigation.otterTarget);
  return (
    <div className="settings-subheader-bar">
      <SettingsCategoryTabs />
      {navigation.activeSettingsApp === "hook" ? (
        <div className="settings-subheader-bar__target">
          <Select
            className="settings-otter-target-select"
            aria-label={t("settings.otterLanguage.targetDeviceTitle")}
            value={navigation.otterTarget}
            disabled={navigation.locked}
            onChange={(event) => navigation.setOtterTarget(event.target.value)}
          >
            <option value="all">{t("settings.otterTarget.allDevices")}</option>
            {missingTarget && <option value={navigation.otterTarget} disabled>{navigation.otterTarget}</option>}
            {navigation.otterDevices.map((device) => (
              <option key={device.id} value={device.id}>
                {device.isLoomHost ? tf("settings.otterTarget.loomHost", { name: device.name }) : device.name}
              </option>
            ))}
          </Select>
        </div>
      ) : null}
    </div>
  );
}

export function SettingsAppSwitcher() {
  const { t } = useUiText();
  const navigation = useSettingsNavigation();
  if (!navigation) return null;
  return (
    <TabsRoot
      className="loom-settings-app-root"
      value={navigation.activeSettingsApp}
      onValueChange={(app) => {
        if (!navigation.locked) navigation.selectSettingsApp(app as SettingsAppId);
      }}
    >
      <TabList className="settings-app-tabs" label={t("settings.page.appTabsAria")}>
        <Tab
          value="loom"
          disabled={navigation.locked && navigation.activeSettingsApp !== "loom"}
          onClick={() => {
            if (!navigation.locked) navigation.selectSettingsApp("loom");
          }}
        >
          Loom
        </Tab>
        <Tab
          value="hook"
          disabled={navigation.locked && navigation.activeSettingsApp !== "hook"}
          onClick={() => {
            if (!navigation.locked) navigation.selectSettingsApp("hook");
          }}
        >
          Otter
        </Tab>
      </TabList>
    </TabsRoot>
  );
}

export function SettingsSearch() {
  const { t } = useUiText();
  const navigation = useSettingsNavigation();
  const [query, setQuery] = useState("");
  if (!navigation) return null;
  const needle = query.trim().toLocaleLowerCase();
  const matches = needle
    ? SETTINGS_SEARCH_CATALOG.filter((entry) => matchesSettingsEntry(entry, needle)).slice(0, 10)
    : [];

  return (
    <SearchCombobox
      compact
      className="loom-settings-search"
      label={t("settings.search.label")}
      placeholder={t("settings.search.label")}
      value={query}
      onValueChange={setQuery}
      maxLength={80}
      clearLabel={t("settings.search.clear")}
      emptyLabel={t("settings.search.empty")}
      disabled={navigation.locked}
      options={matches.map((entry) => ({
        value: `${entry.app}:${entry.category}:${entry.id}`,
        label: t(entry.titleKey),
        description: `${entry.app === "loom" ? "Loom" : "Otter"} · ${t(settingsSectionLabelKey(entry.category))}`,
      }))}
      onSelect={(compositeId) => {
        const matched = matches.find((entry) => `${entry.app}:${entry.category}:${entry.id}` === compositeId);
        if (!matched || navigation.locked) return;
        navigation.locate(matched.app, matched.category, matched.id);
        setQuery("");
      }}
    />
  );
}

export function ShellPageTitle({ title }: { title: string; settings?: boolean }) {
  return (
    <h1 className="loom-page-title">
      <span aria-current="page">{title}</span>
    </h1>
  );
}
