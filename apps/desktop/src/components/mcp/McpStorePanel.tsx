// Renders compact MCP marketplace cards without decorative icons or redundant source badges.
import { ActionTooltip, Badge, Button, EmptyState, IconButton, Panel, TabPanel } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import type { LoomMcpServer } from "../../services/loomApi";
import {
  findInstalledMcpServer,
  mcpMarketCategoryLabel,
  type McpMarketServer,
  type McpMarketplaceTestSnapshot,
  type McpPaginationItem,
} from "../../services/mcpMarketplace";
import { McpIcon } from "./McpIcon";

interface McpStorePanelProps {
  hidden: boolean;
  marketServers: readonly McpMarketServer[];
  installedServers: readonly LoomMcpServer[];
  testSnapshots: Readonly<Record<string, McpMarketplaceTestSnapshot>>;
  busyServerId: string | null;
  busyMarketplaceId: string | null;
  operationBusy: boolean;
  totalPages: number;
  currentPage: number;
  paginationItems: readonly McpPaginationItem[];
  onPageChange: (page: number) => void;
  onOpenSource: (marketItem: McpMarketServer) => void;
  onInstall: (marketItem: McpMarketServer) => void;
  onTest: (server: LoomMcpServer) => void;
}

export function McpStorePanel({
  hidden,
  marketServers,
  installedServers,
  testSnapshots,
  busyServerId,
  busyMarketplaceId,
  operationBusy,
  totalPages,
  currentPage,
  paginationItems,
  onPageChange,
  onOpenSource,
  onInstall,
  onTest,
}: McpStorePanelProps) {
  const { t, tf } = useUiText();

  return (
    <TabPanel value="store" forceMount className="art-hub__surface mcp-hub__surface" hidden={hidden}>
      <div className="mcp-card-grid">
        {marketServers.length ? (
          marketServers.map((marketItem) => {
            const configured = findInstalledMcpServer(installedServers, marketItem);
            const configuredSnapshot = configured ? testSnapshots[configured.id] : undefined;
            const configuredBusy = configured ? busyServerId === configured.id : false;
            const categoryLabel =
              marketItem.sourceKind === "trove"
                ? `Trove${marketItem.installSource.version ? ` v${marketItem.installSource.version}` : ""}`
                : mcpMarketCategoryLabel(marketItem.category);
            const transportLabel =
              marketItem.installOptions[0]?.transport === "streamable-http" ? "HTTP" : "stdio";
            const metaLabel = `${categoryLabel} · ${transportLabel}`;

            return (
              <Panel
                className="mcp-card mcp-store-card"
                data-source={configured ? "installed" : marketItem.sourceKind}
                aria-label={marketItem.name}
                key={marketItem.id}
              >
                <div className="mcp-store-card__top">
                  <div className="mcp-store-card__title">
                    <h3 title={marketItem.name}>{marketItem.name}</h3>
                    <span className="mcp-store-card__meta">{metaLabel}</span>
                  </div>
                  <div className="mcp-store-card__controls">
                    <ActionTooltip label={t("mcp.store.openOverview")}>
                      <IconButton
                        className="mcp-store-card__source-action"
                        compact
                        variant="quiet"
                        label={tf("mcp.store.openOverviewFor", { name: marketItem.name })}
                        onClick={() => onOpenSource(marketItem)}
                      >
                        <McpIcon kind="external" />
                      </IconButton>
                    </ActionTooltip>
                    {configured ? (
                      configuredSnapshot?.status === "error" ? (
                        <Button
                          compact
                          loading={configuredBusy}
                          aria-label={tf("mcp.store.retryConnectionFor", { name: marketItem.name })}
                          disabled={operationBusy || configured.enabled === false}
                          onClick={() => onTest(configured)}
                        >
                          {t("mcp.action.retry")}
                        </Button>
                      ) : (
                        <Badge tone="neutral">{t("mcp.health.installed")}</Badge>
                      )
                    ) : (
                      <Button
                        compact
                        loading={busyMarketplaceId === marketItem.id}
                        disabled={operationBusy}
                        onClick={() => onInstall(marketItem)}
                      >
                        {t("mcp.action.install")}
                      </Button>
                    )}
                  </div>
                </div>
                <p className="mcp-store-card__summary" title={marketItem.description}>
                  {marketItem.description}
                </p>
              </Panel>
            );
          })
        ) : (
          <EmptyState title={t("mcp.store.empty")} />
        )}
      </div>

      {totalPages > 1 ? (
        <nav className="mcp-hub__pagination" aria-label={t("mcp.store.paginationAria")}>
          <div className="mcp-hub__pagination-controls">
            <Button
              compact
              aria-label={t("mcp.store.prevPage")}
              disabled={currentPage <= 1}
              onClick={() => onPageChange(Math.max(1, currentPage - 1))}
            >
              {t("mcp.store.prevPage")}
            </Button>
            {paginationItems.map((item) =>
              typeof item === "number" ? (
                <Button
                  compact
                  key={item}
                  aria-label={tf("mcp.store.pageNumber", { page: item })}
                  aria-current={item === currentPage ? "page" : undefined}
                  onClick={() => onPageChange(item)}
                >
                  {item}
                </Button>
              ) : (
                <span className="mcp-hub__page-ellipsis" aria-hidden="true" key={item}>
                  …
                </span>
              ),
            )}
            <Button
              compact
              aria-label={t("mcp.store.nextPage")}
              disabled={currentPage >= totalPages}
              onClick={() => onPageChange(Math.min(totalPages, currentPage + 1))}
            >
              {t("mcp.store.nextPage")}
            </Button>
          </div>
        </nav>
      ) : null}
    </TabPanel>
  );
}
