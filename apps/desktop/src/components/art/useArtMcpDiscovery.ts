// Owns automatic MCP tool discovery, schema port import, and stale-request cleanup.
import { useCallback, useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { useUiText } from "../../i18n/index.ts";
import { testMcpConnection, type LoomMcpServer } from "../../services/loomApi";
import { portsFromMcpToolSchema } from "../../services/workflowStudio";
import type { StudioMessage } from "../app/appShell";
import { portDraftFromParsedPort, type ArtWizardPortDraft } from "./artWizardModel";

export function useArtMcpDiscovery({
  baseUrl,
  mode,
  mcpServers,
  mcpServerId,
  mcpToolName,
  setMcpToolName,
  setInputPorts,
  setOutputPorts,
  setWizardMessage,
}: {
  baseUrl: string;
  mode?: string;
  mcpServers: LoomMcpServer[];
  mcpServerId: string;
  mcpToolName: string;
  setMcpToolName: Dispatch<SetStateAction<string>>;
  setInputPorts: Dispatch<SetStateAction<ArtWizardPortDraft[]>>;
  setOutputPorts: Dispatch<SetStateAction<ArtWizardPortDraft[]>>;
  setWizardMessage: Dispatch<SetStateAction<StudioMessage | null>>;
}) {
  const { t } = useUiText();
  const [mcpTools, setMcpTools] = useState<unknown[]>([]);
  const [selectedMcpSchemaToolName, setSelectedMcpSchemaToolName] = useState("");
  const [mcpDiscoveryBusy, setMcpDiscoveryBusy] = useState(false);
  const mcpDiscoveryVersionRef = useRef(0);

  const mcpToolLabel = useCallback((tool: unknown) => {
    if (tool && typeof tool === "object" && !Array.isArray(tool)) {
      const record = tool as Record<string, unknown>;
      if (typeof record.name === "string" && record.name.trim()) return record.name.trim();
    }
    return "mcp_tool";
  }, []);

  const applyToolSchema = useCallback(
    (toolObj: unknown) => {
      const parsed = portsFromMcpToolSchema(toolObj);
      if (!parsed) return;
      setMcpToolName(parsed.toolName);
      if (parsed.suggestedInputs.length) {
        setInputPorts(parsed.suggestedInputs.map((port) => portDraftFromParsedPort(port, "input")));
      }
      if (parsed.suggestedOutputs.length) {
        setOutputPorts(parsed.suggestedOutputs.map((port) => portDraftFromParsedPort(port, "output")));
      }
    },
    [setInputPorts, setMcpToolName, setOutputPorts],
  );

  const discoverMcpTools = useCallback(async () => {
    const server = mcpServers.find((item) => item.id === mcpServerId);
    if (!server) {
      setMcpTools([]);
      return;
    }
    const requestVersion = ++mcpDiscoveryVersionRef.current;
    setMcpDiscoveryBusy(true);
    try {
      const result = await testMcpConnection(baseUrl, server);
      if (requestVersion !== mcpDiscoveryVersionRef.current) return;
      const tools = Array.isArray(result.tools) ? result.tools : [];
      setMcpTools(tools);
      const firstTool = tools[0];
      const firstToolName = firstTool ? mcpToolLabel(firstTool) : "";
      setSelectedMcpSchemaToolName(firstToolName);
      if (firstTool) {
        applyToolSchema(firstTool);
      } else if (firstToolName && !mcpToolName.trim()) {
        setMcpToolName(firstToolName);
      }
    } catch {
      if (requestVersion === mcpDiscoveryVersionRef.current) {
        setMcpTools([]);
      }
    } finally {
      if (requestVersion === mcpDiscoveryVersionRef.current) setMcpDiscoveryBusy(false);
    }
  }, [applyToolSchema, baseUrl, mcpServerId, mcpServers, mcpToolLabel, mcpToolName, setMcpToolName]);

  useEffect(() => {
    if (mode !== "mcp" || !mcpServerId) return;
    void discoverMcpTools();
  }, [discoverMcpTools, mcpServerId, mode]);

  const selectDiscoveredMcpTool = (toolName: string) => {
    setSelectedMcpSchemaToolName(toolName);
    setMcpToolName(toolName);
    const toolObj = mcpTools.find((item) => mcpToolLabel(item) === toolName);
    if (toolObj) applyToolSchema(toolObj);
  };

  const useSelectedMcpToolSchema = () => {
    const tool = mcpTools.find((item) => mcpToolLabel(item) === selectedMcpSchemaToolName);
    if (!tool) {
      setWizardMessage({ kind: "error", text: t("art.wizard.mcp.error.missingInputSchema") });
      return;
    }
    applyToolSchema(tool);
  };

  useEffect(
    () => () => {
      mcpDiscoveryVersionRef.current += 1;
    },
    [],
  );

  return {
    mcpTools,
    selectedMcpSchemaToolName,
    setSelectedMcpSchemaToolName: selectDiscoveredMcpTool,
    mcpDiscoveryBusy,
    mcpToolLabel,
    discoverMcpTools,
    useSelectedMcpToolSchema,
  };
}
