// Renders compact, non-stretching Capability cards with inline AI model binding and modal settings.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Badge, Button, EmptyState, Notice, Panel, Switch, Tab, TabList, TabPanel, TabsRoot } from "@neuro/ui";
import { useUiText } from "../../../i18n/index.ts";
import { startSerialDisplayPolling } from "../../../services/displayPolling";
import type { CapabilityCatalogItem, CapabilityPluginRecord } from "../../../services/loomApi";
import {
  type AiModelInventory,
  type AiStatus,
  buildModelPackageGroups,
  type CapabilityModelBinding,
  getAiModels,
  getAiStatus,
  type ModelPackageGroups,
  saveCapabilityModelBinding,
} from "../../../services/loomApi/aiModels";
import { errorMessage } from "../../../services/loomApi/transport";
import { pushAppToast } from "../../feedback/AppFeedback";
import { CapabilityModelSelector } from "./CapabilityModelSelector";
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

function capabilityUsesAi(permissions?: string[], features?: string[]): boolean {
  return Boolean(
    features?.includes("model-broker.v1") || permissions?.includes("loom.network.brokered"),
  );
}

function InstalledCapabilityCard({
  plugin,
  diskBytes,
  granted,
  busy,
  usesAi,
  modelBinding,
  modelGroups,
  onChangeModel,
  onConfigureAi,
  onDisable,
  onEnable,
  onOpenSettings,
  onUninstall,
}: {
  plugin: CapabilityPluginRecord;
  diskBytes: number;
  granted?: string[];
  busy: boolean;
  usesAi: boolean;
  modelBinding?: CapabilityModelBinding | null;
  modelGroups: ModelPackageGroups;
  onChangeModel: (next: CapabilityModelBinding | null) => void;
  onConfigureAi?: () => void;
  onDisable: () => void;
  onEnable: () => void;
  onOpenSettings: () => void;
  onUninstall: () => void;
}) {
  const { t } = useUiText();
  const activeVersion = activeCapabilityVersion(plugin);
  const shownVersion = activeVersion ?? plugin.versions[plugin.versions.length - 1];
  const isActive = plugin.status === "active";
  const hasPendingPermissions = granted && plugin.requestedPermissions.some((perm) => !granted.includes(perm));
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

      {plugin.description ? (
        <p className="capability-card__summary" title={plugin.description}>
          {plugin.description}
        </p>
      ) : null}

      {usesAi ? (
        <div className="capability-card__model-row">
          <span className="capability-card__model-label">{t("settings.ai.capability.modelLabel")}</span>
          <CapabilityModelSelector
            ariaLabel={`${plugin.name} ${t("settings.ai.capability.modelLabel")}`}
            binding={modelBinding}
            groups={modelGroups}
            disabled={busy}
            onChange={onChangeModel}
            onConfigureAi={onConfigureAi}
          />
        </div>
      ) : null}

      <div className="capability-card__bottom">
        <div className="capability-card__meta">
          {shownVersion?.version ? <code>v{shownVersion.version}</code> : null}
          {diskBytes > 0 ? <span>{formatCapabilityBytes(diskBytes)}</span> : null}
          {!granted ? (
            <Badge tone="warning">{t("settings.capabilities.permissionUnknown")}</Badge>
          ) : needsAttention ? (
            <Badge tone="warning">
              {plugin.status === "faulted" || plugin.runtimeFailures.count > 0
                ? capabilityStatusLabel.faulted
                : t("settings.capabilities.permissionPending")}
            </Badge>
          ) : !isActive ? <Badge tone="neutral">{capabilityStatusLabel[plugin.status]}</Badge> : null}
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
  usesAi,
  onInstall,
}: {
  item: CapabilityCatalogItem;
  installed?: CapabilityPluginRecord;
  busy: boolean;
  usesAi: boolean;
  onInstall: () => void;
}) {
  const { t } = useUiText();
  const installedSameVersion = installed?.versions.some(
    (version) => version.version === item.entry.version,
  );
  return (
    <Panel className="capability-card capability-card--catalog" aria-label={item.entry.name}>
      <div className="capability-card__top">
        <h3 className="capability-card__title" title={item.entry.name}>
          {item.entry.name}
        </h3>
        {installedSameVersion ? (
          <Badge tone="neutral">{t("settings.capabilities.installedSameVersion")}</Badge>
        ) : (
          <Button compact disabled={busy || !item.compatible} onClick={onInstall}>
            {installed
              ? t("settings.capabilities.verifyAndUpdate")
              : t("settings.capabilities.verifyAndInstall")}
          </Button>
        )}
      </div>
      <p className="capability-card__summary capability-card__summary--clamp" title={item.entry.description}>
        {item.entry.description}
      </p>
      <div className="capability-card__meta">
        <code>v{item.entry.version}</code>
        <span>{formatCapabilityBytes(item.entry.package.bytes)}</span>
        {usesAi ? <Badge tone="neutral">{t("settings.ai.capability.aiBadge")}</Badge> : null}
        {!item.compatible ? (
          <Badge tone="warning">{t("settings.capabilities.incompatible")}</Badge>
        ) : null}
      </div>
    </Panel>
  );
}

interface PanelProps {
  baseUrl: string;
  online?: boolean;
  onConfigureAi?: () => void;
}

export function CapabilityExtensionsPanel(props: PanelProps) {
  const { t } = useUiText();
  if (props.online === false) return <Notice>{t("settings.capabilities.offline")}</Notice>;
  // Remount before paint: drafts, reviews and outstanding requests belong to one service.
  return <CapabilitySession key={props.baseUrl} {...props} />;
}

function CapabilitySession({ baseUrl, onConfigureAi }: PanelProps) {
  const { t, tf } = useUiText();
  const controller = useCapabilityExtensionsController(baseUrl);
  const { isCurrent, installed, directory, permissions } = controller;
  const busy = !controller.writable || Boolean(controller.busyPluginId);
  const [tab, setTab] = useState<CapabilityTab>("installed");
  const [editingPluginId, setEditingPluginId] = useState<string | null>(null);
  const [aiInventory, setAiInventory] = useState<AiModelInventory | null>(null);
  const [aiStatus, setAiStatus] = useState<AiStatus | null>(null);
  const [bindingBusyId, setBindingBusyId] = useState<string | null>(null);
  const aiQueryRef = useRef(0);
  const bindingExecutingRef = useRef(false);

  useEffect(() => {
    setAiInventory(null);
    setAiStatus(null);
    let active = true;
    const stop = startSerialDisplayPolling(async () => {
      if (bindingExecutingRef.current) return;
      const revision = ++aiQueryRef.current;
      try {
        const [inv, status] = await Promise.all([getAiModels(baseUrl), getAiStatus(baseUrl)]);
        if (active && revision === aiQueryRef.current) {
          setAiInventory(inv);
          setAiStatus(status);
        }
      } catch {
        if (active && revision === aiQueryRef.current) {
          setAiInventory(null);
          setAiStatus(null);
        }
      }
    }, 8000);
    return () => {
      active = false;
      stop();
    };
  }, [baseUrl]);

  const modelGroups = useMemo(
    () => buildModelPackageGroups(aiInventory, aiStatus),
    [aiInventory, aiStatus],
  );

  const updateModelBinding = useCallback(
    async (qualifiedId: string, nextBinding: CapabilityModelBinding | null) => {
      if (bindingExecutingRef.current) return;
      bindingExecutingRef.current = true;
      ++aiQueryRef.current;
      setBindingBusyId(qualifiedId);
      try {
        const nextInv = await saveCapabilityModelBinding(baseUrl, qualifiedId, nextBinding);
        if (!isCurrent()) return;
        setAiInventory(nextInv);
        pushAppToast({ level: "info", text: t("settings.ai.capability.boundToast") });
      } catch (error) {
        if (isCurrent()) pushAppToast({ level: "error", text: errorMessage(error) });
      } finally {
        bindingExecutingRef.current = false;
        setBindingBusyId(null);
      }
    },
    [baseUrl, isCurrent, t],
  );

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const installedById = useMemo(
    () => new Map(controller.snapshot.plugins.map((plugin) => [plugin.qualifiedId, plugin])),
    [controller.snapshot.plugins],
  );
  const grantsByScope = useMemo(
    () =>
      new Map(
        controller.grants?.map((grant) => [
          `${grant.qualifiedId}:${grant.packageDigest}`,
          grant.permissions,
        ]),
      ),
    [controller.grants],
  );
  const officialOcr = controller.catalog.packages.find(
    (item) => item.entry.qualifiedId === OFFICIAL_OCR_QUALIFIED_ID,
  );
  const editingPlugin = editingPluginId ? (installedById.get(editingPluginId) ?? null) : null;
  const editingUsesAi = editingPlugin
    ? capabilityUsesAi(
        editingPlugin.requestedPermissions,
        controller.snapshot.requiredFeaturesByPlugin?.[editingPlugin.qualifiedId],
      )
    : false;

  return (
    <TabsRoot asChild value={tab} onValueChange={(value) => setTab(value as CapabilityTab)}>
      <section className="capability-settings" aria-label={t("settings.capabilities.title")}>
        <div className="capability-settings__toolbar">
          <TabList className="capability-settings__tabs" label={t("settings.capabilities.sourceTabsAria")}>
            <Tab value="installed">
              {installed.value ? tf("settings.capabilities.tabInstalledCount", { count: controller.snapshot.plugins.length })
                : t("settings.capabilities.tabInstalled")}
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
              disabled={busy}
              onClick={() => fileInputRef.current?.click()}
            >
              {t("settings.capabilities.installLocalZip")}
            </Button>
          </div>
        </div>

        {installed.phase === "ready" && !installedById.has(OFFICIAL_OCR_QUALIFIED_ID) && directory.phase === "ready" ? (
          <OfficialOcrCapabilityCard
            installed={installedById.get(OFFICIAL_OCR_QUALIFIED_ID)}
            catalogItem={controller.catalogReady ? officialOcr : undefined}
            catalogConfigured={controller.catalog.configured}
            loading={permissions.phase === "loading"}
            busy={busy}
            onInstall={(item) => void controller.installFromCatalog(item)}
            onManage={() => setTab("installed")}
          />
        ) : null}

        {([
          [installed, "settings.capabilities.error.loadInstalledFailed"],
          [permissions, "settings.capabilities.permissionUnknown"],
          [directory, "settings.capabilities.error.catalogFailed"],
        ] as const).map(([resource, key]) => resource.phase === "failed" ? (
          <Notice key={key} tone="danger">
            <span>{t(key)}</span>
            <Button compact onClick={() => void resource.retry()}>{t("settings.capabilities.retry")}</Button>
          </Notice>
        ) : null)}

        <TabPanel value="installed">
          {controller.snapshot.plugins.length ? (
            <div className="capability-card-grid">
              {controller.snapshot.plugins.map((plugin) => {
                const activeDigest =
                  plugin.activeDigest ?? plugin.versions[plugin.versions.length - 1]?.digest ?? "";
                const features = controller.snapshot.requiredFeaturesByPlugin?.[plugin.qualifiedId];
                const usesAi = capabilityUsesAi(plugin.requestedPermissions, features);
                return (
                  <InstalledCapabilityCard
                    key={plugin.qualifiedId}
                    plugin={plugin}
                    diskBytes={controller.snapshot.diskBytesByPlugin[plugin.qualifiedId] ?? 0}
                    granted={permissions.phase === "ready" ? grantsByScope.get(`${plugin.qualifiedId}:${activeDigest}`) ?? [] : undefined}
                    busy={busy || bindingBusyId === plugin.qualifiedId}
                    usesAi={usesAi}
                    modelBinding={aiInventory?.settings.capabilityModels?.[plugin.qualifiedId] ?? null}
                    modelGroups={modelGroups}
                    onChangeModel={(next) => void updateModelBinding(plugin.qualifiedId, next)}
                    onConfigureAi={onConfigureAi}
                    onDisable={() => void controller.disable(plugin)}
                    onEnable={() => controller.requestEnable(plugin)}
                    onOpenSettings={() => setEditingPluginId(plugin.qualifiedId)}
                    onUninstall={() => void controller.uninstall(plugin)}
                  />
                );
              })}
            </div>
          ) : installed.phase === "ready" ? (
            <EmptyState compact title={t("settings.capabilities.emptyInstalled")} />
          ) : installed.phase === "loading" ? t("settings.capabilities.ocr.loadingStatus") : null}
        </TabPanel>

        <TabPanel value="catalog">
          {controller.catalog.configured && controller.catalog.packages.length ? (
            <div className="capability-card-grid">
              {controller.catalog.packages.map((item) => {
                const api = item.entry.hostCompatibility.loomCapabilityApi;
                const usesAi = capabilityUsesAi(item.entry.permissions, [
                  ...api.requiredFeatures,
                  ...api.optionalFeatures,
                ]);
                return (
                  <CatalogCapabilityCard
                    key={`${item.entry.qualifiedId}:${item.entry.version}`}
                    item={item}
                    installed={installedById.get(item.entry.qualifiedId)}
                    busy={busy || !controller.catalogReady}
                    usesAi={usesAi}
                    onInstall={() => void controller.installFromCatalog(item)}
                  />
                );
              })}
            </div>
          ) : directory.phase === "ready" ? (
            <EmptyState
              compact
              title={
                controller.catalog.configured
                  ? t("settings.capabilities.emptyCatalogConfigured")
                  : t("settings.capabilities.emptyCatalogUnconfigured")
              }
            />
          ) : directory.phase === "loading" ? t("settings.capabilities.ocr.loadingStatus") : null}
        </TabPanel>

        <CapabilitySettingsEditor
          plugin={editingPlugin}
          baseUrl={baseUrl}
          disabled={busy}
          usesAi={editingUsesAi}
          modelBinding={
            editingPlugin
              ? (aiInventory?.settings.capabilityModels?.[editingPlugin.qualifiedId] ?? null)
              : null
          }
          modelGroups={modelGroups}
          onChangeModel={
            editingPlugin
              ? (next) => void updateModelBinding(editingPlugin.qualifiedId, next)
              : undefined
          }
          onConfigureAi={
            onConfigureAi
              ? () => {
                  setEditingPluginId(null);
                  onConfigureAi();
                }
              : undefined
          }
          onClose={() => setEditingPluginId(null)}
          onRollback={(plugin) => controller.requestRollback(plugin)}
        />

        <CapabilityPermissionDialog
          review={controller.permissionReview}
          busy={busy}
          onCancel={() => controller.setPermissionReview(null)}
          onConfirm={() => void controller.confirmPermissionReview()}
        />
      </section>
    </TabsRoot>
  );
}
