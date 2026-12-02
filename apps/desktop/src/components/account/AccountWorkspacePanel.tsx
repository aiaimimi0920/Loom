// Dedicated Account workspace: minimal NAccount bar + third-party account hosting.
import {
  Badge,
  Button,
  Input,
  Notice,
  Tab,
  TabList,
  TabsRoot,
} from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { ShellIcon } from "../app/appShell";
import { HostedAccountDialog } from "./HostedAccountDialog";
import { PlatformIcon } from "./platformIcons";
import { type HostedVaultFilter, useHostedAccountsController } from "./useHostedAccountsController";
import type { useUnifiedAccountSession } from "./useUnifiedAccountSession";

type AccountWorkspaceProps = {
  baseUrl: string;
  online: boolean;
  session: ReturnType<typeof useUnifiedAccountSession>;
  refreshTick?: number;
};

export function AccountWorkspacePanel(props: AccountWorkspaceProps) {
  // The controller AND its password form belong to this daemon/principal, not to the app shell.
  const owner = JSON.stringify([props.baseUrl, props.online, props.session.principal]);
  return <AccountWorkspace key={owner} {...props} />;
}

function AccountWorkspace({ baseUrl, online, session, refreshTick = 0 }: AccountWorkspaceProps) {
  const { t, tf } = useUiText();
  const {
    signedIn,
    principal,
    displayName,
    email,
    avatarUrl,
    avatarInitial,
    pendingUrl,
    remoteRevokeWarning,
    busy: sessionBusy,
    error: sessionError,
    canStartSignIn,
    startSignIn,
    openBrowserAuth,
    openAccountCenter,
    cancelOrSignOut,
  } = session;

  const vault = useHostedAccountsController(baseUrl, online, signedIn, refreshTick);
  const showSourceTabs =
    signedIn && ((vault.counts.cloud > 0 && vault.counts.local > 0) || vault.filter !== "all");
  const showSearch = vault.counts.all >= 6 || Boolean(vault.query);
  const showEmail = Boolean(email) && email.toLowerCase() !== displayName.toLowerCase();

  return (
    <section className="settings-page settings-workspace account-workspace-root" aria-label={t("shell.nav.account")}>
      <div className="account-workspace__stack">
        <div className="settings-card-surface account-identity-card">
          {!signedIn && !pendingUrl ? (
            <div className="account-identity-card__row">
              <div className="account-identity-card__person">
                <span className="account-identity-card__avatar account-identity-card__avatar--placeholder" aria-hidden="true">
                  <ShellIcon kind="account" />
                </span>
                <strong>NAccount</strong>
              </div>
              <div className="account-identity-card__actions">
                <Button
                  compact
                  variant="primary"
                  loading={sessionBusy}
                  disabled={!canStartSignIn}
                  onClick={() => void startSignIn()}
                >
                  {t("account.naccount.signInAction")}
                </Button>
              </div>
            </div>
          ) : null}

          {!signedIn && pendingUrl ? (
            <div className="account-identity-card__row">
              <div className="account-identity-card__person">
                <span className="account-identity-card__avatar account-identity-card__avatar--placeholder" aria-hidden="true">
                  <ShellIcon kind="account" />
                </span>
                <strong>{t("account.naccount.pendingTitle")}</strong>
              </div>
              <div className="account-identity-card__actions">
                <Button compact variant="primary" disabled={sessionBusy} onClick={() => void openBrowserAuth()}>
                  {t("account.naccount.reopenBrowser")}
                </Button>
                <Button compact loading={sessionBusy} disabled={sessionBusy} onClick={() => void cancelOrSignOut()}>
                  {t("account.naccount.cancelAuth")}
                </Button>
              </div>
            </div>
          ) : null}

          {signedIn ? (
            <div className="account-identity-card__row">
              <div className="account-identity-card__person">
                <span className="account-identity-card__avatar-wrap" aria-hidden="true">
                  <span className="account-identity-card__avatar">
                    {avatarUrl ? (
                      <img className="account-identity-card__avatar-img" src={avatarUrl} alt="" />
                    ) : (
                      avatarInitial
                    )}
                  </span>
                  <span className="account-identity-card__online-dot" />
                </span>
                <div className="account-identity-card__inline">
                  <strong>{displayName}</strong>
                  {showEmail ? <span className="account-identity-card__email">{email}</span> : null}
                </div>
              </div>
              <div className="account-identity-card__actions">
                <Button compact variant="quiet" onClick={() => void openAccountCenter()}>
                  {t("account.naccount.accountCenter")}
                </Button>
                <Button compact disabled={sessionBusy} onClick={() => void cancelOrSignOut()}>
                  {t("account.naccount.signOutLocal")}
                </Button>
              </div>
            </div>
          ) : null}

          {remoteRevokeWarning ? <Notice tone="warning">{remoteRevokeWarning}</Notice> : null}
          {sessionError ? <Notice tone="danger">{sessionError}</Notice> : null}
        </div>

        <div className="settings-card-surface hosted-vault-card">
          <div className="hosted-vault-card__header">
            <div className="hosted-vault-card__header-left">
              <strong>{t("account.vault.title")}</strong>
              {showSourceTabs ? (
                <TabsRoot
                  value={vault.filter}
                  onValueChange={(value) => vault.setFilter(value as HostedVaultFilter)}
                >
                  <TabList className="hosted-vault-filter-tabs" label={t("account.vault.filterAria")}>
                    <Tab value="all" onClick={() => vault.setFilter("all")}>
                      <span>{tf("account.vault.filterAll", { count: vault.counts.all })}</span>
                    </Tab>
                    <Tab value="cloud" onClick={() => vault.setFilter("cloud")}>
                      <span>{tf("account.vault.filterCloud", { count: vault.counts.cloud })}</span>
                    </Tab>
                    <Tab value="local" onClick={() => vault.setFilter("local")}>
                      <span>{tf("account.vault.filterLocal", { count: vault.counts.local })}</span>
                    </Tab>
                  </TabList>
                </TabsRoot>
              ) : null}
            </div>

            <div className="hosted-vault-card__header-actions">
              {showSearch ? (
                <Input
                  className="hosted-vault-card__search"
                  aria-label={t("account.vault.searchPlaceholder")}
                  placeholder={t("account.vault.searchPlaceholder")}
                  value={vault.query}
                  onChange={(event) => vault.setQuery(event.target.value)}
                />
              ) : null}
              {signedIn && vault.counts.local > 0 ? (
                <Button
                  compact
                  loading={vault.syncingId === "__all__"}
                  disabled={Boolean(vault.syncingId) || vault.busy}
                  onClick={() => void vault.syncAllLocal()}
                >
                  {tf("account.vault.syncAllLocal", { count: vault.counts.local })}
                </Button>
              ) : null}
              <Button compact variant="primary" disabled={!online} onClick={vault.openCreateDialog}>
                {t("account.vault.addAccount")}
              </Button>
            </div>
          </div>

          {vault.cloudWarning ? (
            <div className="hosted-vault-card__banner">
              <Notice tone="warning">{t("account.vault.cloudWarning")}</Notice>
            </div>
          ) : null}

          {vault.error && !vault.dialogOpen ? (
            <div className="hosted-vault-card__banner">
              <Notice tone="danger">{vault.error}</Notice>
            </div>
          ) : null}

          {vault.filteredAccounts.length === 0 ? (
            <div className="hosted-vault-card__empty">
              <span>
                {vault.counts.all === 0 ? t("account.vault.emptyAll") : t("account.vault.emptyFiltered")}
              </span>
            </div>
          ) : (
            <div className="hosted-vault-list">
              {vault.filteredAccounts.map((entry) => {
                const hasCustomLabel =
                  Boolean(entry.label) &&
                  entry.label.toLowerCase() !== entry.platformName.toLowerCase();
                return (
                  <div key={`${entry.source}:${entry.id}`} className="hosted-vault-row">
                    <div className="hosted-vault-row__main">
                      <span className="hosted-vault-row__icon">
                        <PlatformIcon platform={entry.platform} />
                      </span>
                      <div className="hosted-vault-row__title">
                        <strong>
                          {hasCustomLabel
                            ? `${entry.platformName} · ${entry.label}`
                            : entry.platformName}
                        </strong>
                        {entry.accountHint ? (
                          <code className="hosted-vault-row__hint">{entry.accountHint}</code>
                        ) : null}
                        {signedIn ? (
                          <Badge tone={entry.source === "cloud" ? "success" : "neutral"}>
                            {entry.source === "cloud"
                              ? t("account.vault.sourceCloud")
                              : t("account.vault.sourceLocal")}
                          </Badge>
                        ) : null}
                      </div>
                    </div>

                    <div className="hosted-vault-row__controls">
                      {signedIn && entry.source === "local" ? (
                        <Button
                          compact
                          loading={vault.syncingId === entry.id}
                          disabled={Boolean(vault.syncingId) || vault.busy}
                          onClick={() => void vault.syncEntry(entry)}
                        >
                          {t("account.vault.syncOne")}
                        </Button>
                      ) : null}

                      <Button
                        compact
                        variant="quiet"
                        disabled={vault.busy}
                        onClick={() => void vault.openEditDialog(entry)}
                      >
                        {t("account.vault.edit")}
                      </Button>
                      <Button
                        compact
                        variant="quiet"
                        disabled={vault.busy}
                        onClick={() => void vault.deleteEntry(entry)}
                      >
                        {t("account.vault.delete")}
                      </Button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {vault.dialogOpen && <HostedAccountDialog
        open={vault.dialogOpen}
        signedIn={signedIn}
        busy={vault.busy}
        error={vault.error}
        editingEntry={vault.editingEntry}
        editingSecrets={vault.editingSecrets}
        onClose={vault.closeDialog}
        onSave={vault.saveEntry}
      />}
    </section>
  );
}
