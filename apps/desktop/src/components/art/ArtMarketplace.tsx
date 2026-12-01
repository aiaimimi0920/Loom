// Renders compact 2-column Art marketplace cards with trust confirmation on unverified packages.
import { Badge, Button, EmptyState, Notice, Panel } from "@neuro/ui";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { uiText, useUiText } from "../../i18n/index.ts";
import { artPackageIdentity, filterArtStoreEntries, officialFrameworkDisplayName } from "../../services/artHubUi";
import { fetchCloudArtCatalog, type CloudArtEntry } from "../../services/cloudCatalog";
import { canInstallCloudPackage, installCloudPackage } from "../../services/cloudPackageInstall";
import type { LoomFramework, LoomToolDefinition } from "../../services/loomApi";
import { requestAppConfirmation } from "../feedback/AppFeedback";

export function ArtStoreCard({
  baseUrl,
  active,
  frameworks,
  installedTools = [],
  selectedFrameworkIds,
  searchText,
  officialOnly,
  refreshToken,
  onInstalled,
}: {
  baseUrl: string;
  active: boolean;
  frameworks: LoomFramework[];
  installedTools?: readonly LoomToolDefinition[];
  selectedFrameworkIds: ReadonlySet<string> | null;
  searchText: string;
  officialOnly: boolean;
  refreshToken: number;
  onInstalled: () => void | Promise<void>;
}) {
  const { t, tf } = useUiText();
  const [catalog, setCatalog] = useState<CloudArtEntry[]>([]);
  const [nextAfter, setNextAfter] = useState<string | null>(null);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [message, setMessage] = useState<{ ok: boolean; text: string } | null>(null);
  const catalogLoadVersion = useRef(0);
  const visibleCatalog = useMemo(
    () => filterArtStoreEntries(catalog, frameworks, selectedFrameworkIds, searchText, officialOnly),
    [catalog, frameworks, officialOnly, searchText, selectedFrameworkIds],
  );
  const installedIdentities = useMemo(() => {
    const ids = new Set<string>();
    for (const tool of installedTools) {
      ids.add(tool.id);
      const pkg = artPackageIdentity(tool);
      if (pkg) ids.add(pkg);
    }
    return ids;
  }, [installedTools]);

  const loadCatalog = useCallback(
    async (after = "") => {
      const version = ++catalogLoadVersion.current;
      setCatalogLoading(true);
      setMessage(null);
      try {
        const { arts, nextAfter } = await fetchCloudArtCatalog(baseUrl, after, {
          section: "loom",
          kind: "art",
          latest: true,
        });
        if (version !== catalogLoadVersion.current) return;
        setCatalog(arts);
        setNextAfter(nextAfter);
      } catch (err) {
        if (version === catalogLoadVersion.current) {
          setMessage({ ok: false, text: err instanceof Error ? err.message : uiText("art.store.loadFailed") });
        }
      } finally {
        if (version === catalogLoadVersion.current) setCatalogLoading(false);
      }
    },
    [baseUrl],
  );

  useEffect(() => {
    if (!active) return;
    void loadCatalog();
    return () => {
      catalogLoadVersion.current += 1;
    };
  }, [active, loadCatalog, refreshToken]);

  const install = async (art: CloudArtEntry) => {
    if (
      art.official !== true &&
      !(await requestAppConfirmation({
        title: t("art.store.unverifiedConfirm.title"),
        message: tf("art.store.unverifiedConfirm.message", { name: art.name ?? art.id }),
        confirmLabel: t("art.store.unverifiedConfirm.confirm"),
        tone: "warning",
      }))
    )
      return;
    setInstallingId(art.id);
    setMessage(null);
    try {
      await installCloudPackage(baseUrl, art.publication);
      setMessage({ ok: true, text: tf("art.store.installedMessage", { name: art.name ?? art.id }) });
      await onInstalled();
    } catch (err) {
      setMessage({ ok: false, text: err instanceof Error ? err.message : t("art.store.installFailed") });
    } finally {
      setInstallingId(null);
    }
  };

  return (
    <section className="content-grid art-store">
      {message ? (
        <Notice
          className="art-store__message"
          tone={message.ok ? "success" : "danger"}
          role={message.ok ? "status" : "alert"}
        >
          <span>{message.text}</span>
          {!message.ok ? (
            <Button compact onClick={() => void loadCatalog()} disabled={catalogLoading} loading={catalogLoading}>
              {t("art.action.retry")}
            </Button>
          ) : null}
        </Notice>
      ) : null}
      {catalogLoading && catalog.length === 0 ? <Notice role="status">{t("art.common.loading")}</Notice> : null}
      {!catalogLoading && !message && visibleCatalog.length === 0 ? (
        <EmptyState title={t("art.store.empty")} />
      ) : null}
      <div className="mcp-card-grid art-store-grid">
        {visibleCatalog.map((entry) => {
          const art =
            catalog.find(
              (item) => (item.qualifiedId || item.id) === (entry.qualifiedId || entry.id),
            ) ?? (entry as CloudArtEntry);
          const frameworkLabel = officialFrameworkDisplayName(art.framework) ?? art.framework ?? "Art";
          const installing = installingId === art.id;
          const isInstalled =
            installedIdentities.has(art.id) ||
            (art.qualifiedId ? installedIdentities.has(art.qualifiedId) : false);

          return (
            <Panel className="mcp-card mcp-store-card art-market-entry" key={art.qualifiedId || art.id}>
              <div className="mcp-store-card__top">
                <div className="mcp-store-card__title">
                  <span className="art-registry-row__tag">{frameworkLabel}</span>
                  <h3 title={art.name ?? art.id}>{art.name ?? art.id}</h3>
                  {art.official === true ? (
                    <Badge tone="success">{t("art.store.badge.official")}</Badge>
                  ) : null}
                </div>
                <div className="mcp-store-card__controls">
                  {isInstalled ? (
                    <Badge tone="neutral">{t("mcp.health.installed")}</Badge>
                  ) : (
                    <Button
                      compact
                      loading={installing}
                      onClick={() => void install(art)}
                      disabled={installingId !== null || !canInstallCloudPackage(art.publication)}
                    >
                      {canInstallCloudPackage(art.publication)
                        ? t("art.action.install")
                        : t("art.store.nonNativePackage")}
                    </Button>
                  )}
                </div>
              </div>
              <div className="art-store-card__bottom">
                <p className="mcp-store-card__summary" title={art.description || ""}>
                  {art.description || art.globalId || art.qualifiedId || art.id}
                </p>
                {art.latestVersion ? (
                  <code className="art-registry-row__version">v{art.latestVersion}</code>
                ) : null}
              </div>
            </Panel>
          );
        })}
      </div>
      {nextAfter && (
        <Button
          compact
          className="art-store__next"
          loading={catalogLoading}
          disabled={catalogLoading || installingId !== null}
          onClick={() => void loadCatalog(nextAfter)}
        >
          {t("art.store.nextPage")}
        </Button>
      )}
    </section>
  );
}
