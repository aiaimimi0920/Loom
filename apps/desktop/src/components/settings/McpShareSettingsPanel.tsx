// Outbound MCP Share Token & Cloud Relay settings panel inside Settings -> MCP.
import { useCallback, useEffect, useRef, useState } from "react";
import { Button, Checkbox, CopyValue, Field, Input, Notice, Switch } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { deleteJson, getJson, postJson, putJson } from "../../services/loomApi/transport";
import { requestAppConfirmation } from "../feedback/AppFeedback";
import { SettingsSectionIcon } from "./settingsModel";

type McpShareScope =
  | "arts:execute"
  | "capabilities:invoke"
  | "screen:read"
  | "devices:control"
  | "projection:control";

interface ShareTokenSummary {
  id: string;
  label: string;
  tokenPrefix: string;
  scopes: McpShareScope[];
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
  stdioCommand: string;
  activeTokenCount: number;
  cloudRelay: CloudRelayStatus;
}

const SCOPE_OPTIONS: readonly { id: McpShareScope; labelKey: string }[] = [
  { id: "arts:execute", labelKey: "settings.mcpShare.scope.artsExecute" },
  { id: "capabilities:invoke", labelKey: "settings.mcpShare.scope.capabilitiesInvoke" },
  { id: "screen:read", labelKey: "settings.mcpShare.scope.screenRead" },
  { id: "devices:control", labelKey: "settings.mcpShare.scope.devicesControl" },
  { id: "projection:control", labelKey: "settings.mcpShare.scope.projectionControl" },
];

export function McpShareSettingsPanel({ baseUrl, online = true }: { baseUrl: string; online?: boolean }) {
  return <McpShareSession key={`${baseUrl}:${String(online)}`} baseUrl={baseUrl} online={online} />;
}

function McpShareSession({ baseUrl, online }: { baseUrl: string; online: boolean }) {
  const { t, tf } = useUiText();
  const [status, setStatus] = useState<McpShareStatusResponse | null>(null);
  const [tokens, setTokens] = useState<ShareTokenSummary[]>([]);
  const [label, setLabel] = useState(() => t("settings.mcpShare.defaultTokenLabel"));
  const [selectedScopes, setSelectedScopes] = useState<McpShareScope[]>([
    "arts:execute",
    "capabilities:invoke",
  ]);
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
    return () => { mounted.current = false; ++reloadVersion.current; };
  }, [online, reload]);

  const toggleScope = (scope: McpShareScope) => {
    setSelectedScopes((prev) =>
      prev.includes(scope) ? prev.filter((item) => item !== scope) : [...prev, scope],
    );
  };

  const handleCreateToken = async () => {
    if (mutationActive.current || !label.trim() || selectedScopes.length === 0) {
      return;
    }
    mutationActive.current = true;
    setBusyAction("create");
    setError(null);
    try {
      const created = await postJson<{ token: string; summary: ShareTokenSummary }>(
        baseUrl,
        "/v1/mcp-share/tokens",
        { label: label.trim(), scopes: selectedScopes },
      );
      if (!mounted.current) return;
      setNewlyIssuedToken(created.token);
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

  const handleRelayPatch = async (patch: Partial<CloudRelayStatus>) => {
    if (!status || mutationActive.current) {
      return;
    }
    const next = { ...status.cloudRelay, ...patch };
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
        // A failed follow-up GET must not roll back the baseline of the next PUT.
        ++reloadVersion.current;
        setStatus((current) => current ? { ...current, cloudRelay: saved } : current);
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
  const stdioCommand = status?.stdioCommand ?? "loom mcp-stdio";

  return (
    <section className="settings-mcp-panel settings-mcp-share-panel" data-setting-id="mcp-share" tabIndex={-1} aria-label={t("settings.mcpShare.panelAria")}>
      <header className="settings-mcp-panel__header settings-group-band">
        <span className="settings-group-band__title">
          <SettingsSectionIcon kind="mcp" />
          <strong>{t("settings.mcpShare.header")}</strong>
        </span>
      </header>
      {error ? <Notice tone="danger" role="alert">{error}</Notice> : null}
      <div className="settings-network-row settings-network-row--stacked">
        <div className="settings-network-row__label">
          <strong>{t("settings.mcpShare.endpointsTitle")}</strong>
        </div>
        <div className="settings-mcp-share__endpoints">
          <div className="settings-mcp-share__endpoint">
            <span>{t("settings.mcpShare.httpEndpointLabel")}</span>
            <CopyValue
              value={httpEndpoint}
              label={tf("common.copyFieldAria", { label: t("settings.mcpShare.httpEndpointLabel") })}
              copiedLabel={t("common.copied")}
              errorLabel={t("common.copyFailed")}
            />
          </div>
          <div className="settings-mcp-share__endpoint">
            <span>{t("settings.mcpShare.stdioCommandLabel")}</span>
            <CopyValue
              value={stdioCommand}
              label={tf("common.copyFieldAria", { label: t("settings.mcpShare.stdioCommandLabel") })}
              copiedLabel={t("common.copied")}
              errorLabel={t("common.copyFailed")}
            />
          </div>
        </div>
      </div>

      <div className="settings-network-row">
        <div className="settings-network-row__label">
          <strong>{t("settings.mcpShare.cloudRelayTitle")}</strong>
        </div>
        <Switch
          className="settings-general-toggle"
          aria-label={t("settings.mcpShare.enableCloudRelayAria")}
          checked={Boolean(status?.cloudRelay.enabled)}
          disabled={busy || !status}
          onChange={(event) => void handleRelayPatch({ enabled: event.target.checked })}
        />
      </div>

      {status?.cloudRelay.enabled ? (
        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{t("settings.mcpShare.exposeMcpTitle")}</strong>
          </div>
          <Switch
            className="settings-general-toggle"
            aria-label={t("settings.mcpShare.exposeMcpTitle")}
            checked={Boolean(status.cloudRelay.exposeMcp)}
            disabled={busy}
            onChange={(event) => void handleRelayPatch({ exposeMcp: event.target.checked })}
          />
        </div>
      ) : null}

      <div className="settings-network-row settings-network-row--stacked">
        <div className="settings-network-row__label">
          <strong>{t("settings.mcpShare.scopeTokenTitle")}</strong>
        </div>
        <div className="settings-mcp-share__scopes" role="group" aria-label={t("settings.mcpShare.scopeTokenTitle")}>
          {SCOPE_OPTIONS.map((opt) => (
            <Checkbox
              key={opt.id}
              label={t(opt.labelKey)}
              checked={selectedScopes.includes(opt.id)}
              disabled={busy}
              onChange={() => toggleScope(opt.id)}
            />
          ))}
        </div>
        <div className="settings-mcp-share__issue">
          <Field label={t("settings.mcpShare.tokenLabelAria")}>
            <Input
              value={label}
              disabled={busy}
              placeholder={t("settings.mcpShare.tokenLabelPlaceholder")}
              onChange={(event) => setLabel(event.target.value)}
            />
          </Field>
          <Button
            loading={busyAction === "create"}
            disabled={busy || !label.trim() || selectedScopes.length === 0}
            onClick={() => void handleCreateToken()}
          >
            {t("settings.mcpShare.createToken")}
          </Button>
        </div>
      </div>

      {newlyIssuedToken ? (
        <Notice tone="warning" role="status" className="settings-mcp-share__issued">
          <strong>{t("settings.mcpShare.newlyIssuedTitle")}</strong>
          <CopyValue
            value={newlyIssuedToken}
            label={t("common.copy")}
            copiedLabel={t("common.copied")}
            errorLabel={t("common.copyFailed")}
          />
        </Notice>
      ) : null}

      {tokens.map((tok) => (
        <div key={tok.id} className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>
              {tok.label} (<code>{tok.tokenPrefix}…</code>)
            </strong>
            <span>{tf("settings.mcpShare.tokenScopes", { scopes: tok.scopes.join(", ") })}</span>
          </div>
          <Button
            compact
            variant="danger"
            className="settings-general-toggle"
            loading={busyAction === `revoke:${tok.id}`}
            disabled={busy}
            onClick={() => void handleRevoke(tok)}
          >
            {t("settings.mcpShare.revoke")}
          </Button>
        </div>
      ))}
    </section>
  );
}
