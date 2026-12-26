import { Badge, Button, Switch } from "@neuro/ui";
import { memo } from "react";
import type { UiTextHandle } from "../../i18n/index.ts";
import { artFrameworkReference, frameworkFilterLabel, isLocallyAuthoredTool } from "../../services/artHubUi";
import { resolveArtMcpDependencies } from "../../services/artMcpDependencies";
import type { LoomFramework, LoomMcpServer, LoomToolDefinition } from "../../services/loomApi";
import { artFrameworkIconLabel } from "../app/appShell";
import { authoredArtVersion } from "./ArtPublishDialog";

export type RegistryAction = "delete" | "toggle" | "publish";
type ToolHandler = (tool: LoomToolDefinition) => Promise<void>;

interface ArtRegistryRowProps {
  tool: LoomToolDefinition;
  ui: UiTextHandle;
  frameworks: ReadonlyMap<string, LoomFramework>;
  mcpServers: ReadonlyMap<string, LoomMcpServer>;
  busyToolId: string | null;
  busyToolAction: RegistryAction | null;
  credentialBusy: boolean;
  setCredentialServer: (server: LoomMcpServer | null) => void;
  publishToolInline: ToolHandler;
  openToolEditor: ToolHandler;
  removeTool: ToolHandler;
  toggleTool: ToolHandler;
}

// Query changes only affect row membership. Snapshot, locale and action changes still update the row.
export const ArtRegistryRow = memo(function ArtRegistryRow({
  tool, ui: { t, tf }, frameworks, mcpServers, busyToolId, busyToolAction, credentialBusy,
  setCredentialServer, publishToolInline, openToolEditor, removeTool, toggleTool,
}: ArtRegistryRowProps) {
  const enabled = tool.enabled !== false;
  const displayName = tool.name || tool.id;
  const frameworkReference = artFrameworkReference(tool) || tool.execution?.type || null;
  const framework = frameworkReference ? frameworks.get(frameworkReference) : undefined;
  const frameworkLabel = framework
    ? frameworkFilterLabel(framework)
    : artFrameworkIconLabel(frameworkReference);
  const versionText = authoredArtVersion(tool);
  const localAuthored = isLocallyAuthoredTool(tool);
  const mcpDependencies = resolveArtMcpDependencies(tool, mcpServers);
  const blockedMcpDependency = mcpDependencies.find((dependency) => dependency.status !== "ready");
  const mcpStatus = blockedMcpDependency?.status;
  const mcpStatusText =
    mcpStatus === "credentials_required"
      ? t("art.registry.mcpStatus.credentialsRequired")
      : mcpStatus === "disabled"
        ? t("art.registry.mcpStatus.disabled")
        : mcpStatus === "missing"
          ? t("art.registry.mcpStatus.missing")
          : null;
  const toolBusy = busyToolId === tool.id;

  return (
    <div className="art-registry-row" data-enabled={enabled}>
      <div className="art-registry-row__main">
        <span className="art-registry-row__tag">{frameworkLabel}</span>
        <strong className="art-registry-row__name" title={displayName}>
          {displayName}
        </strong>
        <code className="art-registry-row__version">v{versionText}</code>
        {mcpStatusText && blockedMcpDependency ? (
          mcpStatus === "credentials_required" && blockedMcpDependency.server ? (
            <Button
              compact
              type="button"
              variant="quiet"
              className="mcp-service-row__warn-pill"
              title={blockedMcpDependency.dependencyId}
              aria-label={tf("art.registry.configureMcpCredentialsAria", {
                art: displayName,
                server: blockedMcpDependency.server.name || blockedMcpDependency.server.id,
              })}
              onClick={() => setCredentialServer(blockedMcpDependency.server)}
              disabled={toolBusy || credentialBusy}
            >
              {mcpStatusText}
            </Button>
          ) : (
            <Badge
              tone={mcpStatus === "missing" ? "danger" : "warning"}
              title={blockedMcpDependency.dependencyId}
            >
              {mcpStatusText}
            </Badge>
          )
        ) : null}
      </div>

      <div className="art-registry-row__actions">
        {localAuthored ? (
          <Button
            compact
            variant="quiet"
            loading={toolBusy && busyToolAction === "publish"}
            disabled={busyToolId !== null}
            onClick={() => void publishToolInline(tool)}
          >
            {t("art.action.publish")}
          </Button>
        ) : null}
        <Button
          compact
          variant="quiet"
          aria-label={tf("art.action.editFor", { name: displayName })}
          disabled={toolBusy}
          onClick={() => void openToolEditor(tool)}
        >
          {t("art.action.edit")}
        </Button>
        <Button
          compact
          variant="quiet"
          className="mcp-service-row__delete"
          aria-label={tf("art.action.deleteFor", { name: displayName })}
          loading={toolBusy && busyToolAction === "delete"}
          disabled={toolBusy}
          onClick={() => void removeTool(tool)}
        >
          {t("art.action.removeShort")}
        </Button>
        <Switch
          className="mcp-service-row__switch"
          aria-label={tf(enabled ? "art.action.disableFor" : "art.action.enableFor", { name: displayName })}
          checked={enabled}
          disabled={toolBusy}
          onChange={() => void toggleTool(tool)}
        />
      </div>
    </div>
  );
});
