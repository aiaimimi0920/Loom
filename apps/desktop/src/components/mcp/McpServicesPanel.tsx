// Renders installed MCP services as high-density single-line rows with direct enable switches.
import { Badge, Button, EmptyState, Panel, Switch, TabPanel } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type { LoomMcpServer } from "../../services/loomApi";
import type { McpMarketplaceTestSnapshot } from "../../services/mcpMarketplace";

interface McpServicesPanelProps {
  hidden: boolean;
  servers: readonly LoomMcpServer[];
  totalCount: number;
  testSnapshots: Readonly<Record<string, McpMarketplaceTestSnapshot>>;
  busyServerId: string | null;
  operationBusy: boolean;
  onEdit: (server: LoomMcpServer) => void;
  onCredentials: (server: LoomMcpServer) => void;
  onTest: (server: LoomMcpServer) => void;
  onToggle: (server: LoomMcpServer) => void;
  onRemove: (server: LoomMcpServer) => void;
}

export function McpServicesPanel({
  hidden,
  servers,
  totalCount,
  testSnapshots,
  busyServerId,
  operationBusy,
  onEdit,
  onCredentials,
  onTest,
  onToggle,
  onRemove,
}: McpServicesPanelProps) {
  const { t, tf } = useUiText();

  return (
    <TabPanel
      value="services"
      forceMount
      className="art-hub__surface mcp-hub__surface"
      aria-busy={busyServerId !== null}
      hidden={hidden}
    >
      {servers.length ? (
        <Panel className="mcp-service-list">
          {servers.map((server) => {
            const enabled = server.enabled !== false;
            const packaged = server.source === "package" && Boolean(server.package);
            const snapshot = testSnapshots[server.id];
            const busy = busyServerId === server.id;
            const missingCred = Boolean(server.credentialRequired && !server.credentialBound);
            const transportTag = packaged
              ? t("mcp.transportTag.package")
              : server.transport === "streamable-http"
                ? "HTTP"
                : "stdio";
            const targetSummary = packaged
              ? `${server.package?.qualifiedId ?? server.id}@${server.package?.version ?? ""}`
              : server.transport === "streamable-http"
                ? (server.url ?? "")
                : [server.command, ...(server.args || [])].filter(Boolean).join(" ");

            return (
              <div
                className="mcp-service-row"
                data-state={enabled ? "enabled" : "disabled"}
                key={server.id}
                aria-busy={busy}
              >
                <div className="mcp-service-row__main">
                  <span className="mcp-service-row__tag">{transportTag}</span>
                  <strong className="mcp-service-row__name" title={server.name}>
                    {server.name}
                  </strong>
                  {targetSummary ? (
                    <code className="mcp-service-row__target" title={targetSummary}>
                      {targetSummary}
                    </code>
                  ) : null}

                  {busy ? (
                    <Badge tone="info" role="status">
                      {t("mcp.service.busy")}
                    </Badge>
                  ) : missingCred ? (
                    <Button
                      compact
                      type="button"
                      variant="quiet"
                      className="mcp-service-row__warn-pill"
                      disabled={operationBusy}
                      onClick={() => onCredentials(server)}
                    >
                      {t("mcp.service.credentialRequired")}
                    </Button>
                  ) : snapshot ? (
                    <Badge
                      tone={snapshot.status === "success" ? "success" : "danger"}
                      role={snapshot.status === "error" ? "alert" : "status"}
                      title={
                        snapshot.status === "success"
                          ? tf("mcp.service.toolsDiscoveredTitle", { count: snapshot.toolCount })
                          : snapshot.error || t("mcp.service.connectionFailed")
                      }
                    >
                      <span className="mcp-card__status-text">
                        {snapshot.status === "success"
                          ? tf("mcp.service.toolsCount", { count: snapshot.toolCount })
                          : snapshot.error || t("mcp.service.connectionFailed")}
                      </span>
                    </Badge>
                  ) : null}

                  {server.usageCount ? (
                    <span className="mcp-service-row__usage">
                      {tf("mcp.service.usedByArts", { count: server.usageCount })}
                    </span>
                  ) : null}
                </div>

                <div className="mcp-service-row__actions">
                  <Button
                    compact
                    variant="quiet"
                    aria-label={tf("mcp.action.testFor", { name: server.name })}
                    disabled={operationBusy || !enabled || missingCred}
                    onClick={() => onTest(server)}
                  >
                    {t("mcp.action.testShort")}
                  </Button>
                  <Button
                    compact
                    variant="quiet"
                    aria-label={
                      packaged || server.credentialRequired
                        ? tf("mcp.action.configureCredentialsFor", { name: server.name })
                        : tf("mcp.action.editFor", { name: server.name })
                    }
                    disabled={operationBusy}
                    onClick={() =>
                      packaged || server.credentialRequired ? onCredentials(server) : onEdit(server)
                    }
                  >
                    {packaged || server.credentialRequired
                      ? t("mcp.action.credentialsShort")
                      : t("mcp.action.edit")}
                  </Button>
                  <Button
                    compact
                    variant="quiet"
                    className="mcp-service-row__delete"
                    aria-label={tf("mcp.action.deleteFor", { name: server.name })}
                    disabled={operationBusy}
                    onClick={() => onRemove(server)}
                  >
                    {t("mcp.action.removeShort")}
                  </Button>
                  <Switch
                    className="mcp-service-row__switch"
                    aria-label={
                      enabled
                        ? tf("mcp.action.disableFor", { name: server.name })
                        : tf("mcp.action.enableFor", { name: server.name })
                    }
                    checked={enabled}
                    disabled={operationBusy}
                    onChange={() => onToggle(server)}
                  />
                </div>
              </div>
            );
          })}
        </Panel>
      ) : (
        <EmptyState title={totalCount === 0 ? t("mcp.service.empty") : t("mcp.store.empty")} />
      )}
    </TabPanel>
  );
}
