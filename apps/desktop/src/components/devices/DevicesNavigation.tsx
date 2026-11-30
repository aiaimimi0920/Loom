// Coordinates Gateway-style left-rail tree navigation and breadcrumb state for Devices workspaces.
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { Tab, TabList, TabsRoot } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";

export type DeviceWorkspaceId = "devices" | "walls" | "projection" | "projection-settings";

export const DEVICE_WORKSPACES: readonly {
  readonly value: DeviceWorkspaceId;
  readonly labelKey:
    | "devices.tabs.devices"
    | "devices.tabs.walls"
    | "devices.tabs.projection"
    | "devices.tabs.projectionSettings";
}[] = [
  { value: "devices", labelKey: "devices.tabs.devices" },
  { value: "walls", labelKey: "devices.tabs.walls" },
  { value: "projection", labelKey: "devices.tabs.projection" },
  { value: "projection-settings", labelKey: "devices.tabs.projectionSettings" },
] as const;

export function deviceWorkspaceLabelKey(workspace: DeviceWorkspaceId) {
  return (
    DEVICE_WORKSPACES.find((item) => item.value === workspace)?.labelKey ?? "devices.tabs.devices"
  );
}

interface DevicesNavigationContextValue {
  activeWorkspace: DeviceWorkspaceId;
  selectWorkspace: (workspace: DeviceWorkspaceId) => void;
}

const DevicesNavigationContext = createContext<DevicesNavigationContextValue | null>(null);

export function DevicesNavigationProvider({ children }: { children: ReactNode }) {
  const [activeWorkspace, setActiveWorkspace] = useState<DeviceWorkspaceId>("devices");

  const selectWorkspace = useCallback((workspace: DeviceWorkspaceId) => {
    if (DEVICE_WORKSPACES.some((item) => item.value === workspace)) {
      setActiveWorkspace(workspace);
    }
  }, []);

  const value = useMemo<DevicesNavigationContextValue>(
    () => ({ activeWorkspace, selectWorkspace }),
    [activeWorkspace, selectWorkspace],
  );

  return (
    <DevicesNavigationContext.Provider value={value}>
      <TabsRoot
        className="loom-devices-navigation-root"
        value={activeWorkspace}
        onValueChange={(next) => selectWorkspace(next as DeviceWorkspaceId)}
      >
        {children}
      </TabsRoot>
    </DevicesNavigationContext.Provider>
  );
}

export function useDevicesNavigation() {
  return useContext(DevicesNavigationContext);
}

export function DevicesCategoryTabs() {
  const { t } = useUiText();
  const navigation = useDevicesNavigation();
  if (!navigation) return null;
  return (
    <TabList className="loom-devices-tabs" label={t("devices.tabs.ariaLabel")}>
      {DEVICE_WORKSPACES.map((item) => (
        <Tab
          key={item.value}
          value={item.value}
          aria-current={navigation.activeWorkspace === item.value ? "page" : undefined}
          onClick={() => navigation.selectWorkspace(item.value)}
        >
          {t(item.labelKey)}
        </Tab>
      ))}
    </TabList>
  );
}
