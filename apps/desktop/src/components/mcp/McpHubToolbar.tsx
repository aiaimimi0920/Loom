// Owns streamlined single-row MCP workspace navigation, conditional search, and unified Add trigger.
import { Button, Input, Select, Tab, TabList } from "@neuro/ui";

import { useUiText } from "../../i18n/index.ts";
import type { LoomMcpServer } from "../../services/loomApi";
import {
  MCP_MARKET_CATEGORIES,
  mcpMarketCategoryLabel,
  type McpMarketCategory,
} from "../../services/mcpMarketplace";
import type { McpEditorState, McpWorkspaceId } from "./McpHubTypes";

const createMcpDraft = (): LoomMcpServer => ({
  id: "",
  name: "",
  description: "",
  transport: "stdio",
  command: "",
  args: [],
  env: {},
  url: "",
  headers: {},
  enabled: true,
});

interface McpHubToolbarProps {
  activeWorkspace: McpWorkspaceId;
  installedCount: number;
  operationBusy: boolean;
  serviceSearchText: string;
  storeSearchText: string;
  marketCategory: McpMarketCategory | "All";
  onServiceSearchChange: (value: string) => void;
  onStoreSearchChange: (value: string) => void;
  onMarketCategoryChange: (category: McpMarketCategory | "All") => void;
  onOpenEditor: (editor: McpEditorState) => void;
}

export function McpHubToolbar({
  activeWorkspace,
  installedCount,
  operationBusy,
  serviceSearchText,
  storeSearchText,
  marketCategory,
  onServiceSearchChange,
  onStoreSearchChange,
  onMarketCategoryChange,
  onOpenEditor,
}: McpHubToolbarProps) {
  const { t, tf } = useUiText();
  const showServiceSearch = installedCount >= 6 || Boolean(serviceSearchText);
  const workspaceItems: Array<{ id: McpWorkspaceId; label: string }> = [
    { id: "services", label: tf("mcp.workspace.servicesCount", { count: installedCount }) },
    { id: "store", label: t("mcp.workspace.store") },
  ];

  return (
    <div className="art-hub__navigation mcp-hub__header">
      <TabList label={t("mcp.workspace.ariaLabel")}>
        {workspaceItems.map((item) => (
          <Tab key={item.id} value={item.id}>
            {item.label}
          </Tab>
        ))}
      </TabList>

      <div className="framework-filter mcp-hub__toolbar">
        <div className="framework-filter__actions mcp-hub__toolbar-actions">
          {activeWorkspace === "services" ? (
            showServiceSearch ? (
              <Input
                compact
                className="mcp-hub__search"
                type="search"
                aria-label={t("mcp.toolbar.searchServicesAria")}
                placeholder={t("mcp.toolbar.searchServicesPlaceholder")}
                value={serviceSearchText}
                onChange={(event) => onServiceSearchChange(event.target.value)}
              />
            ) : null
          ) : (
            <>
              <Select
                compact
                className="mcp-hub__category"
                aria-label={t("mcp.toolbar.categoryAria")}
                value={marketCategory}
                onChange={(event) => onMarketCategoryChange(event.target.value as McpMarketCategory | "All")}
              >
                <option value="All">{t("mcp.category.all")}</option>
                {MCP_MARKET_CATEGORIES.map((category) => (
                  <option key={category} value={category}>
                    {mcpMarketCategoryLabel(category)}
                  </option>
                ))}
              </Select>
              <Input
                compact
                className="mcp-hub__search"
                type="search"
                aria-label={t("mcp.toolbar.searchStoreAria")}
                placeholder={t("mcp.toolbar.searchStorePlaceholder")}
                value={storeSearchText}
                onChange={(event) => onStoreSearchChange(event.target.value)}
              />
            </>
          )}
        </div>
        {activeWorkspace === "services" ? (
          <div className="mcp-hub__toolbar-primary">
            <Button
              compact
              variant="primary"
              disabled={operationBusy}
              onClick={() => onOpenEditor({ mode: "create", server: createMcpDraft() })}
            >
              {t("mcp.toolbar.add")}
            </Button>
          </div>
        ) : null}
      </div>
    </div>
  );
}
