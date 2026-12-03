// Renders compact, non-stretching Capability cards with direct Switches and modal settings.
import { useMemo, useRef, useState } from "react";
import { Badge, Button, EmptyState, Notice, Panel, Switch, Tab, TabList, TabPanel, TabsRoot } from "@neuro/ui";
import { useUiText } from "../../../i18n/index.ts";
import type { CapabilityCatalogItem, CapabilityPluginRecord } from "../../../services/loomApi";
import { CapabilityPermissionDialog } from "./CapabilityPermissionDialog";
import { CapabilitySettingsEditor } from "./CapabilitySettingsEditor";
import {
  OFFICIAL_OCR_QUALIFIED_ID,
  OfficialOcrCapabilityCard,
} from "./OfficialOcrCapabilityCard";
import {
  activeCapabilityVersion,
  capabilityStatusLabel,
  formatCapabilityBytes,
} from "./capabilityPresentation";
import { useCapabilityExtensionsController } from "./useCapabilityExtensionsController";

type CapabilityTab = "installed" | "catalog";

function InstalledCapabilityCard({
  plugin,
  diskBytes,
  granted,
  busy,
  onDisable,
  onEnable,
  onOpenSettings,
  onUninstall,
}: {
  plugin: CapabilityPluginRecord;
  diskBytes: number;
  granted: string[];
  busy: boolean;
  onDisable: () => void;
  onEnable: () => void;
  onOpenSettings: () => void;
  onUninstall: () => void;
}) {
  const { t } = useUiText();
  const activeVersion = activeCapabilityVersion(plugin);
  const shownVersion = activeVersion ?? plugin.versions[plugin.versions.length - 1];
  const isActive = plugin.status === "active";
  const hasPendingPermissions = plugin.requestedPermissions.some((perm) => !granted.includes(perm));
  const needsAttention =
    plugin.status === "faulted" ||
    plugin.status === "approval_required" ||
    plugin.runtimeFailures.count > 0 ||
    (!isActive && hasPendingPermissions);

  return (
    <Panel className="capability-card" data-active={isActive} aria-label={plugin.name}>
      <div className="capability-card__top">
        <h3 className="capability-card__title" title={plugin.name}>
          {plugin.name}
        </h3>
        <Switch
          aria-label={plugin.name}
          checked={isActive}
          disabled={busy || !shownVersion}
          onChange={() => {
            if (isActive) onDisable();
            else onEnable();
          }}
        />
      </div>

      <div className="capability-card__bottom">
        <div className="capability-card__meta">
          {shownVersion?.version ? <code>v{shownVersion.version}</code> : null}
          {diskBytes > 0 ? <span>{formatCapabilityBytes(diskBytes)}</span> : null}
          {needsAttention ? (
            <Badge tone="warning">
              {plugin.status === "faulted" || plugin.runtimeFailures.count > 0
                ? capabilityStatusLabel.faulted
                : t("settings.capabilities.permissionPending")}
            </Badge>
          ) : null}
        </div>
        <div className="capability-card__actions">
          <Button compact variant="quiet" disabled={busy} onClick={onOpenSettings}>
            {t("settings.capabilities.settingsShort")}
          </Button>
          <Button
            compact
            variant="quiet"
            className="capability-card__uninstall"
            disabled={busy}
            onClick={onUninstall}
          >
            {t("settings.capabilities.uninstallAction")}
          </Button>
        </div>
      </div>
    </Panel>
  );
}

function CatalogCapabilityCard({
  item,
  installed,
  busy,
  onInstall,
}: {
  item: CapabilityCatalogItem;
  installed?: CapabilityPluginRecord;
  busy: boolean;
  onInstall: () => void;
}) {
  const { t } = useUiText();
  const installedSameVersion = installed?.versions.some((version) => version.version === item.entry.version);
  return (
    <Panel className="capability-card capability-card--catalog" aria-label={item.entry.name}>
      <div className="capability-card__top">
        <h3 className="capability-card__title" title={item.entry.name}>
          {item.entry.name}
        </h3>
        {installedSameVersion ? (
          <Badge tone="neutral">{t("settings.capabilities.installedSameVersion")}</Badge>
        ) : (
          <Button
            compact
            disabled={busy || !item.compatible}
            onClick={onInstall}
          >
            {installed ? t("settings.capabilities.verifyAndUpdate") : t("settings.capabilities.verifyAndInstall")}
          </Button>
        )}
      </div>
      <p className="capability-card__summary" title={item.entry.description}>
        {item.entry.description}
      </p>
      <div className="capability-card__meta">
        <code>v{item.entry.version}</code>
        <span>{formatCapabilityBytes(item.entry.package.bytes)}</span>
        {!item.compatible ? <Badge tone="warning">{t("settings.capabilities.incompatible")}</Badge> : null}
      </div>
    </Panel>
  );
}

export function CapabilityExtensionsPanel({ baseUrl, online = true }: { baseUrl: string; online?: boolean }) {
  const { t, tf } = useUiText();
  const controller = useCapabilityExtensionsController(baseUrl, online);
  const [tab, setTab] = useState<CapabilityTab>("installed");
  const [editingPluginId, setEditingPluginId] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const installedById = useMemo(
    () => new Map(controller.snapshot.plugins.map((plugin) => [plugin.qualifiedId, plugin])),
    [controller.snapshot.plugins],
  );
  const grantsByScope = useMemo(
    () =>
      new Map(
        controller.grants.map((grant) => [`${grant.qualifiedId}:${grant.packageDigest}`, grant.permissions]),
      ),
    [controller.grants],
  );
  const officialOcr = controller.catalog.packages.find(
    (item) => item.entry.qualifiedId === OFFICIAL_OCR_QUALIFIED_ID,
  );
  const editingPlugin = editingPluginId ? (installedById.get(editingPluginId) ?? null) : null;

  return (
    <TabsRoot asChild value={tab} onValueChange={(value) => setTab(value as CapabilityTab)}>
      <section className="capability-settings" aria-label={t("settings.capabilities.title")}>
        <div className="capability-settings__toolbar">
          <TabList className="capability-settings__tabs" label={t("settings.capabilities.sourceTabsAria")}>
            <Tab value="installed">
              {tf("settings.capabilities.tabInstalledCount", { count: controller.snapshot.plugins.length })}
            </Tab>
            <Tab value="catalog">
              {controller.catalog.packages.length > 0
                ? tf("settings.capabilities.tabCatalogCount", { count: controller.catalog.packages.length })
                : t("settings.capabilities.tabCatalog")}
            </Tab>
          </TabList>
          <div className="capability-settings__header-actions">
            <input
              ref={fileInputRef}
              type="file"
              accept=".zip,application/zip"
              hidden
              onChange={(event) => {
                const file = event.currentTarget.files?.[0];
                event.currentTarget.value = "";
                if (file) void controller.installFromFile(file);
              }}
            />
            <Button
              compact
              variant="primary"
              disabled={Boolean(controller.busyPluginId)}
              onClick={() => fileInputRef.current?.click()}
            >
              {t("settings.capabilities.installLocalZip")}
            </Button>
          </div>
        </div>

        {!installedById.has(OFFICIAL_OCR_QUALIFIED_ID) && officialOcr ? (
          <OfficialOcrCapabilityCard
            installed={installedById.get(OFFICIAL_OCR_QUALIFIED_ID)}
            catalogItem={officialOcr}
            catalogConfigured={controller.catalog.configured}
            catalogDiagnostic={controller.catalog.diagnostic}
            loading={controller.loading}
            busy={Boolean(controller.busyPluginId)}
            onInstall={(item) => void controller.installFromCatalog(item)}
            onManage={() => setTab("installed")}
          />
        ) : null}

        {controller.loadError ? (
          <Notice tone="danger">
            <span>{controller.loadError}</span>
            <Button compact onClick={() => void controller.refresh()}>
              {t("settings.capabilities.retry")}
            </Button>
          </Notice>
        ) : null}

        <TabPanel value="installed">
          {controller.snapshot.plugins.length ? (
            <div className="capability-card-grid">
              {controller.snapshot.plugins.map((plugin) => {
                const activeDigest =
                  plugin.activeDigest ?? plugin.versions[plugin.versions.length - 1]?.digest ?? "";
                return (
                  <InstalledCapabilityCard
                    key={plugin.qualifiedId}
                    plugin={plugin}
                    diskBytes={controller.snapshot.diskBytesByPlugin[plugin.qualifiedId] ?? 0}
                    granted={grantsByScope.get(`${plugin.qualifiedId}:${activeDigest}`) ?? []}
                    busy={controller.busyPluginId === plugin.qualifiedId}
                    onDisable={() => void controller.disable(plugin)}
                    onEnable={() => controller.requestEnable(plugin)}
                    onOpenSettings={() => setEditingPluginId(plugin.qualifiedId)}
                    onUninstall={() => void controller.uninstall(plugin)}
                  />
                );
              })}
            </div>
          ) : (
            <EmptyState compact title={t("settings.capabilities.emptyInstalled")} />
          )}
        </TabPanel>

        <TabPanel value="catalog">
          {controller.catalog.configured && controller.catalog.packages.length ? (
            <div className="capability-card-grid">
              {controller.catalog.packages.map((item) => (
                <CatalogCapabilityCard
                  key={`${item.entry.qualifiedId}:${item.entry.version}`}
                  item={item}
                  installed={installedById.get(item.entry.qualifiedId)}
                  busy={controller.busyPluginId === item.entry.qualifiedId}
                  onInstall={() => void controller.installFromCatalog(item)}
                />
              ))}
            </div>
          ) : (
            <EmptyState
              compact
              title={
                controller.catalog.configured
                  ? t("settings.capabilities.emptyCatalogConfigured")
                  : t("settings.capabilities.emptyCatalogUnconfigured")
              }
            />
          )}
        </TabPanel>

        <CapabilitySettingsEditor
          plugin={editingPlugin}
          baseUrl={baseUrl}
          disabled={Boolean(controller.busyPluginId)}
          onClose={() => setEditingPluginId(null)}
          onRollback={(plugin) => controller.requestRollback(plugin)}
        />

        <CapabilityPermissionDialog
          review={controller.permissionReview}
          busy={Boolean(controller.busyPluginId)}
          onCancel={() => controller.setPermissionReview(null)}
          onConfirm={() => void controller.confirmPermissionReview()}
        />
      </section>
    </TabsRoot>
  );
}
