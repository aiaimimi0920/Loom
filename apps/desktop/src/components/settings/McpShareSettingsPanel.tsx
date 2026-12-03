// Outbound HTTP-only MCP Server & Token Sharing card inside Settings -> Loom -> MCP.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Button, CopyButton, Input, MultiSelect, Notice, Switch } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { deleteJson, getJson, postJson, putJson } from "../../services/loomApi/transport";
import { requestAppConfirmation } from "../feedback/AppFeedback";
import { SettingsSectionIcon } from "./settingsModel";

type WireMcpShareScope =
  | "arts:execute"
  | "capabilities:invoke"
  | "screen:read"
  | "devices:control"
  | "projection:control";

type ScopeGroupId = "tools" | "screen_read" | "screen_push" | "devices";

interface ShareTokenSummary {
  id: string;
  label: string;
  tokenPrefix: string;
  scopes: WireMcpShareScope[];
  createdAtMs: number;
}

interface CloudRelayStatus {
  enabled: boolean;
  signedIn: boolean;
  accountId?: string | null;
  relayUrl?: string | null;
  exposeMcp: boolean;
  exposeProjectionRelay: boolean;
}

interface McpShareStatusResponse {
  httpEndpoint: string;
  activeTokenCount: number;
  cloudRelay: CloudRelayStatus;
}

const SCOPE_GROUPS: readonly {
  id: ScopeGroupId;
  labelKey: string;
  hintKey: string;
  wireScopes: readonly WireMcpShareScope[];
}[] = [
  {
    id: "tools",
    labelKey: "settings.mcpShare.scopeGroup.tools",
    hintKey: "settings.mcpShare.scopeGroup.toolsHint",
    wireScopes: ["arts:execute", "capabilities:invoke"],
  },
  {
    id: "screen_read",
    labelKey: "settings.mcpShare.scopeGroup.screenRead",
    hintKey: "settings.mcpShare.scopeGroup.screenReadHint",
    wireScopes: ["screen:read"],
  },
  {
    id: "screen_push",
    labelKey: "settings.mcpShare.scopeGroup.screenPush",
    hintKey: "settings.mcpShare.scopeGroup.screenPushHint",
    wireScopes: ["projection:control"],
  },
  {
    id: "devices",
    labelKey: "settings.mcpShare.scopeGroup.devices",
    hintKey: "settings.mcpShare.scopeGroup.devicesHint",
    wireScopes: ["devices:control"],
  },
];

function buildMcpClientJson(endpoint: string, tokenPlaceholder: string): string {
  return JSON.stringify(
    {
      mcpServers: {
        loom: {
          url: endpoint,
          headers: {
            Authorization: `Bearer ${tokenPlaceholder}`,
          },
        },
      },
    },
    null,
    2,
  );
}

function buildAiOnboardingPrompt(endpoint: string, tokenPlaceholder: string): string {
  return [
    `Connect to my local Loom MCP HTTP server:`,
    `Endpoint: ${endpoint}`,
    `Header: Authorization: Bearer ${tokenPlaceholder}`,
    `mcpServers JSON:`,
    buildMcpClientJson(endpoint, tokenPlaceholder),
  ].join("\n");
}

function formatTokenGroupLabels(scopes: readonly WireMcpShareScope[], t: (key: string) => string): string[] {
  const result: string[] = [];
  for (const group of SCOPE_GROUPS) {
    if (group.wireScopes.some((wire) => scopes.includes(wire))) {
      result.push(t(group.labelKey));
    }
  }
  return result;
}

export function McpShareSettingsPanel({ baseUrl, online = true }: { baseUrl: string; online?: boolean }) {
  return <McpShareSession key={`${baseUrl}:${String(online)}`} baseUrl={baseUrl} online={online} />;
}

function McpShareSession({ baseUrl, online }: { baseUrl: string; online: boolean }) {
  const { t, tf } = useUiText();
  const [status, setStatus] = useState<McpShareStatusResponse | null>(null);
  const [tokens, setTokens] = useState<ShareTokenSummary[]>([]);
  const [label, setLabel] = useState("");
  const [selectedGroups, setSelectedGroups] = useState<string[]>(["tools"]);
  const [newlyIssuedToken, setNewlyIssuedToken] = useState<string | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const mounted = useRef(false);
  const mutationActive = useRef(false);
  const reloadVersion = useRef(0);
  const busy = busyAction !== null;

  const showError = (cause: unknown) => {
    if (mounted.current) setError(cause instanceof Error ? cause.message : String(cause));
  };

  const reload = useCallback(async () => {
    const version = ++reloadVersion.current;
    try {
      const [statusData, tokensData] = await Promise.all([
        getJson<McpShareStatusResponse>(baseUrl, "/v1/mcp-share/status"),
        getJson<{ tokens: ShareTokenSummary[] }>(baseUrl, "/v1/mcp-share/tokens"),
      ]);
      if (mounted.current && version === reloadVersion.current) {
        setStatus(statusData);
        setTokens(tokensData.tokens ?? []);
      }
    } catch (cause) {
      if (version === reloadVersion.current) showError(cause);
    }
  }, [baseUrl]);

  useEffect(() => {
    mounted.current = true;
    if (online) void reload();
    return () => {
      mounted.current = false;
      ++reloadVersion.current;
    };
  }, [online, reload]);

  const scopeOptions = useMemo(
    () =>
      SCOPE_GROUPS.map((group) => ({
        value: group.id,
        label: t(group.labelKey),
        meta: t(group.hintKey),
      })),
    [t],
  );

  const formatScopeSummary = useCallback(
    (count: number) => {
      if (count <= 0) return t("settings.mcpShare.scopeSelectLabel");
      if (count >= SCOPE_GROUPS.length) return t("settings.mcpShare.scopeAllSelected");
      const labels = SCOPE_GROUPS.filter((group) => selectedGroups.includes(group.id)).map((group) =>
        t(group.labelKey),
      );
      if (labels.length <= 2) {
        return tf("settings.mcpShare.scopeSelectedSummary", {
          scopes: labels.join(t("mcp.listSeparator")),
        });
      }
      return tf("settings.mcpShare.scopeCountSummary", { count: labels.length });
    },
    [selectedGroups, t, tf],
  );

  const handleCreateToken = async () => {
    if (mutationActive.current || selectedGroups.length === 0) return;
    const wireScopes = Array.from(
      new Set(
        SCOPE_GROUPS.filter((group) => selectedGroups.includes(group.id)).flatMap(
          (group) => group.wireScopes,
        ),
      ),
    );
    if (wireScopes.length === 0) return;
    const tokenLabel = label.trim() || t("settings.mcpShare.defaultTokenLabel");
    mutationActive.current = true;
    setBusyAction("create");
    setError(null);
    try {
      const created = await postJson<{ token: string; summary: ShareTokenSummary }>(
        baseUrl,
        "/v1/mcp-share/tokens",
        { label: tokenLabel, scopes: wireScopes },
      );
      if (!mounted.current) return;
      setNewlyIssuedToken(created.token);
      setLabel("");
      await reload();
    } catch (cause) {
      showError(cause);
    } finally {
      mutationActive.current = false;
      if (mounted.current) setBusyAction(null);
    }
  };

  const handleRevoke = async (tok: ShareTokenSummary) => {
    if (mutationActive.current) return;
    const sessionVersion = reloadVersion.current;
    const accepted = await requestAppConfirmation({
      title: t("settings.mcpShare.revokeConfirmTitle"),
      message: tf("settings.mcpShare.revokeConfirmMessage", {
        label: tok.label,
        prefix: tok.tokenPrefix,
      }),
      confirmLabel: t("settings.mcpShare.revoke"),
      tone: "danger",
    });
    if (!accepted || !mounted.current || sessionVersion !== reloadVersion.current || mutationActive.current) {
      return;
    }
    mutationActive.current = true;
    setBusyAction(`revoke:${tok.id}`);
    setError(null);
    try {
      await deleteJson(baseUrl, `/v1/mcp-share/tokens/${encodeURIComponent(tok.id)}`);
      if (mounted.current) await reload();
    } catch (cause) {
      showError(cause);
    } finally {
      mutationActive.current = false;
      if (mounted.current) setBusyAction(null);
    }
  };

  const handleRelayToggle = async (checked: boolean) => {
    if (!status || mutationActive.current) return;
    const next = { ...status.cloudRelay, enabled: checked, exposeMcp: checked };
    mutationActive.current = true;
    setBusyAction("relay");
    setError(null);
    try {
      const saved = await putJson<CloudRelayStatus>(baseUrl, "/v1/cloud-relay/config", {
        enabled: next.enabled,
        relayUrl: next.relayUrl ?? null,
        exposeMcp: next.exposeMcp,
        exposeProjectionRelay: next.exposeProjectionRelay,
      });
      if (mounted.current) {
        ++reloadVersion.current;
        setStatus((current) => (current ? { ...current, cloudRelay: saved } : current));
        await reload();
      }
    } catch (cause) {
      showError(cause);
    } finally {
      mutationActive.current = false;
      if (mounted.current) setBusyAction(null);
    }
  };

  const httpEndpoint = status?.httpEndpoint ?? `${baseUrl}/mcp`;
  const relayChecked = Boolean(status?.cloudRelay.enabled && status?.cloudRelay.exposeMcp);
  const placeholderOrToken = newlyIssuedToken ?? "<YOUR_LOOM_TOKEN>";

  return (
    <section
      className="settings-mcp-panel settings-mcp-share-panel"
      data-setting-id="mcp-share"
      tabIndex={-1}
      aria-label={t("settings.mcpShare.panelAria")}
    >
      <header className="settings-mcp-panel__header settings-group-band">
        <span className="settings-group-band__title">
          <SettingsSectionIcon kind="mcp" />
          <strong>{t("settings.mcpShare.header")}</strong>
        </span>
        <div className="settings-mcp-share__relay-toggle">
          <span>{t("settings.mcpShare.cloudRelayShort")}</span>
          <Switch
            aria-label={t("settings.mcpShare.enableCloudRelayAria")}
            checked={relayChecked}
            disabled={busy || !status}
            onChange={(event) => void handleRelayToggle(event.target.checked)}
          />
        </div>
      </header>

      {error ? <Notice tone="danger" role="alert">{error}</Notice> : null}

      <div className="settings-network-row">
        <div className="settings-mcp-share__endpoint-inline">
          <strong>{t("settings.mcpShare.endpointRowLabel")}</strong>
          <code className="settings-mcp-share__endpoint-code">{httpEndpoint}</code>
        </div>
        <div className="settings-network-row__actions">
          <CopyButton
            compact
            label={t("settings.mcpShare.copyJson")}
            copiedLabel={t("common.copied")}
            errorLabel={t("common.copyFailed")}
            onCopy={() => navigator.clipboard.writeText(buildMcpClientJson(httpEndpoint, placeholderOrToken))}
          >
            {t("settings.mcpShare.copyJson")}
          </CopyButton>
          <CopyButton
            compact
            label={t("settings.mcpShare.copyForAi")}
            copiedLabel={t("common.copied")}
            errorLabel={t("common.copyFailed")}
            onCopy={() => navigator.clipboard.writeText(buildAiOnboardingPrompt(httpEndpoint, placeholderOrToken))}
          >
            {t("settings.mcpShare.copyForAi")}
          </CopyButton>
          <CopyButton
            compact
            label={t("settings.mcpShare.copyEndpoint")}
            copiedLabel={t("common.copied")}
            errorLabel={t("common.copyFailed")}
            onCopy={() => navigator.clipboard.writeText(httpEndpoint)}
          >
            {t("settings.mcpShare.copyEndpoint")}
          </CopyButton>
        </div>
      </div>

      <div className="settings-mcp-share__composer">
        <Input
          aria-label={t("settings.mcpShare.tokenLabelAria")}
          value={label}
          maxLength={80}
          disabled={busy}
          placeholder={t("settings.mcpShare.tokenNotePlaceholder")}
          onChange={(event) => setLabel(event.target.value)}
        />
        <MultiSelect
          compact
          className="settings-mcp-share__scope-picker"
          label={t("settings.mcpShare.scopeSelectLabel")}
          options={scopeOptions}
          values={selectedGroups}
          disabled={busy}
          formatSummary={formatScopeSummary}
          onValuesChange={setSelectedGroups}
        />
        <Button
          compact
          variant="primary"
          loading={busyAction === "create"}
          disabled={busy || selectedGroups.length === 0}
          onClick={() => void handleCreateToken()}
        >
          {t("settings.mcpShare.createToken")}
        </Button>
      </div>

      {newlyIssuedToken ? (
        <div className="settings-mcp-share__issued-banner">
          <code>{newlyIssuedToken}</code>
          <div className="settings-network-row__actions">
            <CopyButton
              compact
              label={t("settings.mcpShare.copyTokenJson")}
              copiedLabel={t("common.copied")}
              errorLabel={t("common.copyFailed")}
              onCopy={() => navigator.clipboard.writeText(buildMcpClientJson(httpEndpoint, newlyIssuedToken))}
            >
              {t("settings.mcpShare.copyTokenJson")}
            </CopyButton>
            <CopyButton
              compact
              label={t("settings.mcpShare.copyForAi")}
              copiedLabel={t("common.copied")}
              errorLabel={t("common.copyFailed")}
              onCopy={() => navigator.clipboard.writeText(buildAiOnboardingPrompt(httpEndpoint, newlyIssuedToken))}
            >
              {t("settings.mcpShare.copyForAi")}
            </CopyButton>
            <CopyButton
              compact
              label={t("settings.mcpShare.copyRawToken")}
              copiedLabel={t("common.copied")}
              errorLabel={t("common.copyFailed")}
              onCopy={() => navigator.clipboard.writeText(newlyIssuedToken)}
            >
              {t("settings.mcpShare.copyRawToken")}
            </CopyButton>
          </div>
        </div>
      ) : null}

      {tokens.map((tok) => {
        const scopeLabels = formatTokenGroupLabels(tok.scopes, t);
        return (
          <div key={tok.id} className="settings-mcp-share__token-row">
            <div className="settings-mcp-share__token-meta">
              <span className="settings-mcp-share__token-dot" aria-hidden="true" />
              <strong>{tok.label}</strong>
              <code>{tok.tokenPrefix}…</code>
              <span>{scopeLabels.join(" · ")}</span>
            </div>
            <Button
              compact
              variant="danger"
              loading={busyAction === `revoke:${tok.id}`}
              disabled={busy}
              onClick={() => void handleRevoke(tok)}
            >
              {t("settings.mcpShare.revoke")}
            </Button>
          </div>
        );
      })}
    </section>
  );
}
