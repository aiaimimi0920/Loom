// Composes Gateway-aligned device workspaces without transferring their lifetimes into the UI library.
import { Tab, TabList, TabPanel, TabsRoot } from "@neuro/ui";
import { useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import {
  DEVICE_WORKSPACES,
  type DeviceWorkspaceId,
  useDevicesNavigation,
} from "./DevicesNavigation";
import { ManagedDevicesPanel } from "./ManagedDevicesPanel";
import { WallManagementPanel } from "./WallManagementPanel";
import { ProjectionPeersPanel } from "./ProjectionPeersPanel";
import { ProjectionSettingsPanel } from "./ProjectionSettingsPanel";
import { OtterConnectionSettings } from "./OtterConnectionSettings";
export { deviceKindLabels } from "./useManagedDevicesController";
export { CredentialFieldDialog } from "../security/CredentialFieldDialog";

export function DeviceManagementPanel(props: { baseUrl: string; online: boolean }) {
  const { t } = useUiText();
  const navigation = useDevicesNavigation();
  const [localPage, setLocalPage] = useState<DeviceWorkspaceId>("devices");
  const page = navigation?.activeWorkspace ?? localPage;
  const setPage = (next: DeviceWorkspaceId) => {
    if (navigation) navigation.selectWorkspace(next);
    else setLocalPage(next);
  };

  return (
    <TabsRoot asChild value={page} onValueChange={(value) => setPage(value as typeof page)}>
      <section className="loom-device-workspaces settings-workspace">
        {!navigation ? (
          <TabList label={t("devices.tabs.ariaLabel")}>
            {DEVICE_WORKSPACES.map((item) => (
              <Tab key={item.value} value={item.value}>
                {t(item.labelKey)}
              </Tab>
            ))}
          </TabList>
        ) : null}
        <TabPanel value="devices" forceMount hidden={page !== "devices"} className="loom-device-sheet">
          <ManagedDevicesPanel {...props} />
          <OtterConnectionSettings key={props.baseUrl} {...props} />
        </TabPanel>
        <TabPanel value="walls" forceMount hidden={page !== "walls"} className="loom-device-sheet">
          <WallManagementPanel key={props.baseUrl} {...props} />
        </TabPanel>
        <TabPanel value="projection" className="loom-device-sheet" hidden={page !== "projection"}>
          {page === "projection" && <ProjectionPeersPanel key={props.baseUrl + String(props.online)} {...props} />}
        </TabPanel>
        <TabPanel value="projection-settings" className="loom-device-sheet" hidden={page !== "projection-settings"}>
          {page === "projection-settings" && (
            <ProjectionSettingsPanel key={props.baseUrl + String(props.online)} {...props} />
          )}
        </TabPanel>
      </section>
    </TabsRoot>
  );
}
