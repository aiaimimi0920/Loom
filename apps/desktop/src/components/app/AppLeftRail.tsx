// Renders the primary left navigation rail, Settings entry, and bottom Account entry.
import { IconButton, NavigationItem as NeuroNavigationItem } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { isDesktopTauriShell } from "../../services/loomRuntimeTarget";
import type { useUnifiedAccountSession } from "../account/useUnifiedAccountSession";
import {
  LoomMark,
  type NavigationItem,
  primaryNavigationItems,
  type SectionId,
  ShellIcon,
  utilityNavigationItems,
} from "./appShell";

export function AppLeftRail({
  activeSection,
  railCollapsed,
  accountSession,
  onToggleRail,
  setActiveSection,
}: {
  activeSection: SectionId;
  railCollapsed: boolean;
  accountSession: ReturnType<typeof useUnifiedAccountSession>;
  onToggleRail: () => void;
  setActiveSection: (section: SectionId) => void;
}) {
  const { t } = useUiText();
  const isAccount = activeSection === "account";
  const primaryLabel = accountSession.signedIn ? accountSession.displayName : t("shell.account.signedOut");

  const renderNavigationItem = (item: NavigationItem) => (
    <NeuroNavigationItem
      className="rail-item"
      active={activeSection === item.id}
      key={item.id}
      title={t(item.labelKey)}
      aria-label={t(item.labelKey)}
      data-testid={item.id === "otter-bridge" ? "nav-otter-bridge" : undefined}
      onClick={() => setActiveSection(item.id)}
    >
      <span className="rail-item__icon">
        <ShellIcon kind={item.icon} />
      </span>
      <span className="rail-item__label">{t(item.labelKey)}</span>
    </NeuroNavigationItem>
  );

  return (
    <aside className="left-rail">
      <div className="app-titlebar__brand" data-tauri-drag-region={isDesktopTauriShell() || undefined}>
        <IconButton
          className="shell-rail-toggle"
          variant="quiet"
          label={railCollapsed ? t("shell.rail.expand") : t("shell.rail.collapse")}
          title={railCollapsed ? t("shell.rail.expand") : t("shell.rail.collapse")}
          aria-expanded={!railCollapsed}
          onClick={onToggleRail}
        >
          <span className="shell-rail-toggle__icon">
            <ShellIcon kind="sidebar" />
          </span>
          <span className="shell-rail-toggle__mark">
            <LoomMark />
          </span>
        </IconButton>
        <span className="app-titlebar__product-mark">
          <LoomMark />
        </span>
        <strong className="app-titlebar__product-name">Loom</strong>
      </div>

      <nav className="rail-nav" aria-label={t("shell.rail.sectionsAria")}>
        {primaryNavigationItems.map(renderNavigationItem)}
      </nav>

      <div className="rail-footer">
        <NeuroNavigationItem
          className="rail-item rail-device-button"
          active={activeSection === "devices"}
          title={t("shell.nav.devices")}
          aria-label={t("shell.nav.devices")}
          onClick={() => setActiveSection("devices")}
        >
          <span className="rail-item__icon">
            <ShellIcon kind="device" />
          </span>
          <span className="rail-item__label">{t("shell.nav.devices")}</span>
        </NeuroNavigationItem>
        <nav className="rail-utility-nav" aria-label={t("shell.rail.utilitiesAria")}>
          {utilityNavigationItems.map(renderNavigationItem)}
        </nav>
        <div className="rail-account-divider">
          <NeuroNavigationItem
            className="rail-item rail-account-button"
            active={isAccount}
            title={primaryLabel}
            aria-label={t("shell.nav.account")}
            onClick={() => setActiveSection("account")}
          >
            <span className="rail-item__icon rail-account-avatar-slot">
              {accountSession.signedIn ? (
                <span className="rail-account-avatar-wrap" aria-hidden="true">
                  <span className="rail-account-avatar">
                    {accountSession.avatarUrl ? (
                      <img className="rail-account-avatar__img" src={accountSession.avatarUrl} alt="" />
                    ) : (
                      accountSession.avatarInitial
                    )}
                  </span>
                  <span className="rail-account-online-dot" />
                </span>
              ) : (
                <ShellIcon kind="account" />
              )}
            </span>
            <span className="rail-item__label">{primaryLabel}</span>
          </NeuroNavigationItem>
        </div>
      </div>
    </aside>
  );
}
