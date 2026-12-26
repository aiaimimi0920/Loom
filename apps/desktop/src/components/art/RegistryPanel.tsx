// Renders installed Arts as high-density single-line rows with inline Publish and direct Switches.
import { EmptyState, Notice, Panel } from "@neuro/ui";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import { artPackageIdentity, filterToolsByFrameworks, indexFrameworksForDisplay } from "../../services/artHubUi";
import { artMcpDependencyIds, indexArtMcpServers } from "../../services/artMcpDependencies";
import {
  autoUpdateArts,
  deleteToolDefinition,
  getArtManagement,
  type LoomArtManagement,
  type LoomArtManagementSettingsInput,
  type LoomFramework,
  LoomMcpServer,
  LoomToolDefinition,
  LoomWorkflowMetadata,
  publishArt,
  saveArtManagementSettings,
  saveToolDefinition,
  uninstallArtPackage,
  updateArtToVersion,
  updateMcpServerCredentials,
} from "../../services/loomApi";
import type { StudioMessage } from "../app/appShell";
import { pushAppToast, requestAppConfirmation, requestAppConfirmationWithOption } from "../feedback/AppFeedback";
import { McpCredentialDialog } from "../mcp/McpHub";
import { AddArtWizard } from "./AddArtWizard";
import { ArtCreationDialog } from "./ArtCreationDialog";
import { ArtEditDialog } from "./ArtEditDialog";
import { ArtRegistryRow, type RegistryAction } from "./ArtRegistryRow";
import type { ArtCreationRequest } from "./artWizardModel";
import { useArtCreationSubmission } from "./useArtCreationSubmission";

export const RegistryPanel = memo(function RegistryPanel({
  tools,
  mcpServers,
  workflows,
  frameworks,
  selectedFrameworkIds,
  searchText = "",
  createDialogOpen,
  createRequest,
  onCloseCreateDialog,
  onPublished,
  reloadFrameworks,
  baseUrl,
  refresh,
}: {
  tools: LoomToolDefinition[];
  mcpServers: LoomMcpServer[];
  workflows: LoomWorkflowMetadata[];
  frameworks: LoomFramework[];
  selectedFrameworkIds: ReadonlySet<string> | null;
  searchText?: string;
  createDialogOpen: boolean;
  createRequest: ArtCreationRequest | null;
  onCloseCreateDialog: () => void;
  onPublished?: () => Promise<void>;
  reloadFrameworks: () => Promise<void>;
  baseUrl: string;
  refresh: () => Promise<void>;
}) {
  const ui = useUiText();
  const { t, tf } = ui;
  const [busyToolId, setBusyToolId] = useState<string | null>(null);
  const [busyToolAction, setBusyToolAction] = useState<RegistryAction | null>(null);
  const [registryMessage, setRegistryMessage] = useState<StudioMessage | null>(null);
  const [editingTool, setEditingTool] = useState<LoomToolDefinition | null>(null);
  const [artManagement, setArtManagement] = useState<LoomArtManagement | null>(null);
  const [artManagementLoading, setArtManagementLoading] = useState(false);
  const [editBusyAction, setEditBusyAction] = useState<"save" | "update" | null>(null);
  const [editError, setEditError] = useState<string | null>(null);
  const [credentialServer, setCredentialServer] = useState<LoomMcpServer | null>(null);
  const [credentialBusy, setCredentialBusy] = useState(false);
  const autoUpdateAttemptedUrl = useRef<string | null>(null);
  const editLoadVersion = useRef(0);
  const { busyWizard, createArtToolFromWizard } = useArtCreationSubmission({
    frameworks,
    workflows,
    baseUrl,
    refresh,
    reloadFrameworks,
    setRegistryMessage,
  });

  const frameworkIndex = useMemo(() => indexFrameworksForDisplay(frameworks), [frameworks]);
  const serverIndex = useMemo(() => indexArtMcpServers(mcpServers), [mcpServers]);
  const byFramework = useMemo(
    () => filterToolsByFrameworks(tools, frameworks, selectedFrameworkIds),
    [frameworks, selectedFrameworkIds, tools],
  );
  const visibleTools = useMemo(() => {
    const query = searchText.trim().toLowerCase();
    if (!query) return byFramework;
    return byFramework.filter(
      (tool) =>
        (tool.name || "").toLowerCase().includes(query) ||
        tool.id.toLowerCase().includes(query) ||
        (tool.description || "").toLowerCase().includes(query),
    );
  }, [byFramework, searchText]);

  useEffect(() => {
    if (createDialogOpen) setRegistryMessage(null);
  }, [createDialogOpen]);

  useEffect(
    () => () => {
      editLoadVersion.current += 1;
    },
    [],
  );

  useEffect(() => {
    if (autoUpdateAttemptedUrl.current === baseUrl) return;
    autoUpdateAttemptedUrl.current = baseUrl;
    let active = true;
    void autoUpdateArts(baseUrl)
      .then((result) => {
        if (active && Array.isArray(result.updated) && result.updated.length) void refresh();
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [baseUrl, refresh]);

  const removeTool = useCallback(async (tool: LoomToolDefinition) => {
    setRegistryMessage(null);
    setBusyToolId(tool.id);
    setBusyToolAction("delete");
    const displayName = tool.name || tool.id;
    try {
      const packageIdentity = artPackageIdentity(tool);
      if (packageIdentity) {
        const mcpDependencies = artMcpDependencyIds(tool);
        const confirmation =
          mcpDependencies.length > 0
            ? await requestAppConfirmationWithOption({
                title: t("art.registry.uninstallConfirm.title"),
                message: tf("art.registry.uninstallConfirm.withMcpMessage", {
                  name: displayName,
                  count: mcpDependencies.length,
                }),
                optionLabel: t("art.registry.uninstallConfirm.removeUnusedMcpOption"),
                optionDefault: false,
                confirmLabel: t("art.action.uninstall"),
                tone: "danger",
              })
            : {
                accepted: await requestAppConfirmation({
                  title: t("art.registry.uninstallConfirm.title"),
                  message: tf("art.registry.uninstallConfirm.basicMessage", { name: displayName }),
                  confirmLabel: t("art.action.uninstall"),
                  tone: "danger",
                }),
                optionSelected: false,
              };
        if (!confirmation.accepted) return;
        const result = await uninstallArtPackage(baseUrl, packageIdentity, {
          removeUnusedMcpServers: confirmation.optionSelected,
        });
        const removedCount = result.removedMcpServers?.length || 0;
        const retainedCount = result.retainedMcpServers?.length || 0;
        pushAppToast({
          level: "info",
          text:
            removedCount || retainedCount
              ? tf("art.registry.uninstalledWithMcpSummary", {
                  name: displayName,
                  removed: removedCount,
                  retained: retainedCount,
                })
              : tf("art.registry.uninstalledMessage", { name: displayName }),
        });
      } else {
        if (
          !(await requestAppConfirmation({
            title: t("art.registry.deleteToolConfirm.title"),
            message: tf("art.registry.deleteToolConfirm.message", { name: displayName }),
            confirmLabel: t("art.action.delete"),
            tone: "danger",
          }))
        )
          return;
        await deleteToolDefinition(baseUrl, tool.id);
      }
      await refresh();
    } catch (error) {
      setRegistryMessage({
        kind: "error",
        text: error instanceof Error ? error.message : t("art.registry.deleteToolFailed"),
      });
    } finally {
      setBusyToolId(null);
      setBusyToolAction(null);
    }
  }, [baseUrl, refresh, t, tf]);

  const toggleTool = useCallback(async (tool: LoomToolDefinition) => {
    const nextEnabled = tool.enabled === false;
    setBusyToolId(tool.id);
    setBusyToolAction("toggle");
    try {
      await saveToolDefinition(baseUrl, { ...tool, enabled: nextEnabled });
      pushAppToast({
        level: "info",
        text: tf(nextEnabled ? "art.registry.enabledMessage" : "art.registry.disabledMessage", {
          name: tool.name || tool.id,
        }),
      });
      await refresh();
    } catch (error) {
      setRegistryMessage({
        kind: "error",
        text: error instanceof Error ? error.message : t("art.registry.toggleFailed"),
      });
    } finally {
      setBusyToolId(null);
      setBusyToolAction(null);
    }
  }, [baseUrl, refresh, t, tf]);

  const publishToolInline = useCallback(async (tool: LoomToolDefinition) => {
    if (busyToolId !== null) return;
    setBusyToolId(tool.id);
    setBusyToolAction("publish");
    setRegistryMessage(null);
    try {
      const result = await publishArt(baseUrl, tool.id);
      if (onPublished) await onPublished();
      else await refresh();
      pushAppToast({
        level: "info",
        text: tf("art.publish.publishedMessage", { name: tool.name || tool.id, globalId: result.globalId }),
      });
    } catch (error) {
      setRegistryMessage({
        kind: "error",
        text: error instanceof Error ? error.message : t("art.publish.failed"),
      });
    } finally {
      setBusyToolId(null);
      setBusyToolAction(null);
    }
  }, [baseUrl, busyToolId, onPublished, refresh, t, tf]);

  const closeToolEditor = useCallback(() => {
    editLoadVersion.current += 1;
    setEditingTool(null);
    setArtManagement(null);
    setArtManagementLoading(false);
    setEditBusyAction(null);
    setEditError(null);
  }, []);

  const openToolEditor = useCallback(async (tool: LoomToolDefinition) => {
    const version = ++editLoadVersion.current;
    setEditingTool(tool);
    setArtManagement(null);
    setArtManagementLoading(true);
    setEditError(null);
    try {
      await autoUpdateArts(baseUrl);
      if (version !== editLoadVersion.current) return;
      const management = await getArtManagement(baseUrl, tool.id);
      if (version === editLoadVersion.current) setArtManagement(management);
    } catch (error) {
      if (version === editLoadVersion.current)
        setEditError(error instanceof Error ? error.message : t("art.registry.loadSettingsFailed"));
    } finally {
      if (version === editLoadVersion.current) setArtManagementLoading(false);
    }
  }, [baseUrl, t]);

  const saveToolEdits = async (input: LoomArtManagementSettingsInput) => {
    if (!artManagement) return;
    setEditBusyAction("save");
    setEditError(null);
    try {
      await saveArtManagementSettings(baseUrl, artManagement.artId, input);
      await refresh();
      closeToolEditor();
    } catch (error) {
      const detail = error instanceof Error ? error.message : t("art.registry.updateFailed");
      setEditError(detail);
    } finally {
      setEditBusyAction(null);
    }
  };

  const updateToolVersion = async (version: string, input: LoomArtManagementSettingsInput) => {
    if (!artManagement) return;
    setEditBusyAction("update");
    setEditError(null);
    try {
      await saveArtManagementSettings(baseUrl, artManagement.artId, input);
      const updated = await updateArtToVersion(baseUrl, artManagement.artId, version);
      setArtManagement(updated);
      await refresh();
    } catch (error) {
      const detail = error instanceof Error ? error.message : t("art.registry.updateVersionFailed");
      setEditError(detail);
    } finally {
      setEditBusyAction(null);
    }
  };

  const saveMcpDependencyCredentials = async (values: Record<string, string>, clear: string[]) => {
    if (!credentialServer || credentialBusy) return;
    setCredentialBusy(true);
    setRegistryMessage(null);
    try {
      await updateMcpServerCredentials(baseUrl, credentialServer.id, values, clear);
      const message = tf("art.registry.mcpCredentialsUpdated", {
        name: credentialServer.name || credentialServer.id,
      });
      setCredentialServer(null);
      pushAppToast({ level: "info", text: message });
      await refresh();
    } catch (error) {
      const detail = error instanceof Error ? error.message : t("art.registry.mcpCredentialsSaveFailed");
      pushAppToast({ level: "error", text: detail });
    } finally {
      setCredentialBusy(false);
    }
  };

  return (
    <section className="content-grid">
      {registryMessage ? (
        <Notice
          tone={registryMessage.kind === "error" ? "danger" : "success"}
          role={registryMessage.kind === "error" ? "alert" : "status"}
        >
          {registryMessage.text}
        </Notice>
      ) : null}

      {visibleTools.length === 0 ? (
        <EmptyState title={tools.length === 0 ? t("art.registry.empty") : t("art.store.empty")} />
      ) : (
        <Panel className="art-registry-list">
          {visibleTools.map((tool) => (
            <ArtRegistryRow
              key={tool.id}
              tool={tool}
              ui={ui}
              frameworks={frameworkIndex}
              mcpServers={serverIndex}
              busyToolId={busyToolId}
              busyToolAction={busyToolAction}
              credentialBusy={credentialBusy}
              setCredentialServer={setCredentialServer}
              publishToolInline={publishToolInline}
              openToolEditor={openToolEditor}
              removeTool={removeTool}
              toggleTool={toggleTool}
            />
          ))}
        </Panel>
      )}

      <ArtEditDialog
        baseUrl={baseUrl}
        tool={editingTool}
        management={artManagement}
        loading={artManagementLoading}
        busyAction={editBusyAction}
        error={editError}
        onClose={closeToolEditor}
        onSave={saveToolEdits}
        onUpdate={updateToolVersion}
      />
      <McpCredentialDialog
        baseUrl={baseUrl}
        server={credentialServer}
        busy={credentialBusy}
        onClose={() => {
          if (!credentialBusy) setCredentialServer(null);
        }}
        onSave={saveMcpDependencyCredentials}
      />
      <ArtCreationDialog
        open={createDialogOpen}
        busy={busyWizard}
        message={registryMessage}
        onClose={onCloseCreateDialog}
      >
        <AddArtWizard
          key={createRequest?.requestId ?? "manual"}
          baseUrl={baseUrl}
          frameworks={frameworks}
          mcpServers={mcpServers}
          workflows={workflows}
          tools={tools}
          initialRequest={createRequest}
          busy={busyWizard}
          onCreate={async (draft) => {
            const created = await createArtToolFromWizard(draft);
            if (created) onCloseCreateDialog();
            return created;
          }}
        />
      </ArtCreationDialog>
    </section>
  );
});
