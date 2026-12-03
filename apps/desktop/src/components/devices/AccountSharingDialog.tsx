// Unified 3-tab Cloud Access modal: Same-Account Cloud Hubs, Friends & Device Exposure, and Temp Auth Codes.
import { Button, Dialog, EmptyState, Input, MultiSelect, SegmentedControl, Select, Switch } from "@neuro/ui";
import { useId, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import { formatRemainingDuration, type AccountSharingTab } from "../../services/accountSharingModel.ts";
import type { ManagedDeviceGroup } from "../../services/managedDeviceGroups.ts";
import { pushAppToast } from "../feedback/AppFeedback.tsx";
import "./AccountSharingDialog.css";
import type { useAccountSharingController } from "./useAccountSharingController.ts";

export function AccountSharingDialog({
  controller,
  localGroups,
  resolveReturnFocus,
}: {
  controller: ReturnType<typeof useAccountSharingController>;
  localGroups: readonly ManagedDeviceGroup[];
  resolveReturnFocus: (target: HTMLElement | null) => HTMLElement | null;
}) {
  const { t, tf } = useUiText();
  const tabControlName = useId();
  const { state, dialogOpen, setDialogOpen, activeTab, setActiveTab, ownDeviceOptions } = controller;

  const [friendDraft, setFriendDraft] = useState("");
  const [grantDeviceIds, setGrantDeviceIds] = useState<string[]>(() =>
    ownDeviceOptions[0] ? [ownDeviceOptions[0].value] : [],
  );
  const [grantTtl, setGrantTtl] = useState("30");
  const [tempHandle, setTempHandle] = useState("");
  const [tempCode, setTempCode] = useState("");

  if (!dialogOpen) return null;

  const sep = t("devices.projectionRules.listSeparator");
  const ownNameById = new Map(ownDeviceOptions.map((item) => [item.value, item.label]));

  const summarizeExposure = (ids: readonly string[]) => {
    const validNames = ids.map((id) => ownNameById.get(id)).filter((v): v is string => Boolean(v));
    if (validNames.length === 0) return t("devices.accountSharing.friends.exposeEmpty");
    if (validNames.length <= 2) return validNames.join(sep);
    return tf("devices.accountSharing.friends.exposeSummaryMany", {
      count: validNames.length,
      preview: validNames.slice(0, 2).join(sep),
    });
  };

  const ownSearch =
    ownDeviceOptions.length > 6
      ? {
          label: t("devices.accountSharing.friends.searchOwnDevices"),
          emptyMessage: t("devices.common.noMatchingDevices"),
        }
      : undefined;

  const localDeviceNames = localGroups.map((group) => group.primary.name);
  const localHubTitle = localDeviceNames[0] ?? t("devices.accountSharing.account.localHubFallback");
  const accountNodeCount = 1 + state.cloudNodes.length;
  const tempTotalCount = state.issuedGrants.length + state.tempSessions.length;
  const effectiveGrantIds = grantDeviceIds.filter((id) => ownNameById.has(id));
  const selectedGrantIds =
    effectiveGrantIds.length > 0 ? effectiveGrantIds : ownDeviceOptions[0] ? [ownDeviceOptions[0].value] : [];

  const copyGrant = async (code: string) => {
    try {
      const payload = state.handle ? `${state.handle} ${code}` : code;
      await navigator.clipboard.writeText(payload);
      pushAppToast({ level: "info", text: t("devices.accountSharing.toast.codeCopied") });
    } catch {
      // Ignore restricted clipboard environments.
    }
  };

  return (
    <Dialog
      open
      title={t("devices.accountSharing.modalTitle")}
      className="loom-device-dialog account-sharing-dialog"
      resolveReturnFocus={resolveReturnFocus}
      onOpenChange={setDialogOpen}
    >
      <div className="account-sharing-body">
        <div className="account-sharing-tabs">
          <SegmentedControl<AccountSharingTab>
            label={t("devices.accountSharing.tabsAriaLabel")}
            name={tabControlName}
            value={activeTab}
            onValueChange={setActiveTab}
            options={[
              { value: "account", label: tf("devices.accountSharing.tabAccount", { count: accountNodeCount }) },
              {
                value: "friends",
                label: tf("devices.accountSharing.tabFriends", { count: state.friends.length }),
              },
              { value: "temp", label: tf("devices.accountSharing.tabTemp", { count: tempTotalCount }) },
            ]}
          />
        </div>

        {activeTab === "account" ? (
          <div className="account-sharing-pane">
            <div className="account-sharing-auth-bar">
              <div className="account-sharing-auth-bar__info">
                <div className="account-sharing-auth-bar__title">
                  <span
                    className={`vs-status-dot${state.signedIn ? " vs-status-dot--online" : ""}`}
                    aria-hidden="true"
                  />
                  <strong>
                    {state.signedIn && state.handle
                      ? state.handle
                      : t("devices.accountSharing.account.signedOutTitle")}
                  </strong>
                  <span className="account-sharing-pill">
                    {state.signedIn
                      ? t("devices.accountSharing.account.statusDaemon")
                      : t("devices.accountSharing.account.statusOffline")}
                  </span>
                </div>
                <span className="account-sharing-muted">{t("devices.accountSharing.account.syncHint")}</span>
              </div>
            </div>

            <div className="account-sharing-list">
              <div className="account-sharing-node-card">
                <div className="account-sharing-node-card__info">
                  <div className="account-sharing-node-card__head">
                    <span className="vs-status-dot vs-status-dot--online" aria-hidden="true" />
                    <strong>{localHubTitle}</strong>
                    <span className="account-sharing-tag">{t("devices.accountSharing.account.localHubBadge")}</span>
                  </div>
                  <span className="account-sharing-muted">
                    {localDeviceNames.length > 0
                      ? tf("devices.accountSharing.account.hostedDevicesSummary", {
                          count: localDeviceNames.length,
                          names: localDeviceNames.join(sep),
                        })
                      : t("devices.accountSharing.account.hostedDevicesEmpty")}
                  </span>
                </div>
                <span className="account-sharing-current-tag">
                  {t("devices.accountSharing.account.currentHubTag")}
                </span>
              </div>

              {state.cloudNodes.length > 0 ? (
                state.cloudNodes.map((node) => (
                  <div key={node.nodeId} className="account-sharing-node-card">
                    <div className="account-sharing-node-card__info">
                      <div className="account-sharing-node-card__head">
                        <span
                          className={`vs-status-dot${node.online ? " vs-status-dot--online" : ""}`}
                          aria-hidden="true"
                        />
                        <strong>{node.name}</strong>
                        <span className="account-sharing-tag account-sharing-tag--cloud">
                          {t("devices.accountSharing.account.cloudSyncBadge")}
                        </span>
                      </div>
                      <span className="account-sharing-muted">
                        {tf("devices.accountSharing.account.hostedDevicesSummary", {
                          count: node.devices.length,
                          names: node.devices.map((d) => d.name).join(sep),
                        })}
                      </span>
                    </div>
                    <Switch
                      label={t("devices.accountSharing.account.joinPoolSwitch")}
                      checked={node.poolEnabled}
                      onChange={(event) => controller.handleToggleCloudPool(node.nodeId, event.target.checked)}
                    />
                  </div>
                ))
              ) : (
                <EmptyState title={t("devices.accountSharing.account.emptyCloudNodes")} compact />
              )}
            </div>
          </div>
        ) : null}

        {activeTab === "friends" ? (
          <div className="account-sharing-pane">
            <form
              className="account-sharing-inline-form"
              onSubmit={(event) => {
                event.preventDefault();
                if (controller.handleAddFriend(friendDraft)) setFriendDraft("");
              }}
            >
              <Input
                aria-label={t("devices.accountSharing.friends.inputAriaLabel")}
                placeholder={t("devices.accountSharing.friends.inputPlaceholder")}
                value={friendDraft}
                maxLength={64}
                onChange={(event) => setFriendDraft(event.target.value)}
              />
              <Button compact variant="primary" type="submit" disabled={!friendDraft.trim()}>
                {t("devices.accountSharing.friends.addAction")}
              </Button>
            </form>

            {state.friends.length === 0 ? (
              <EmptyState title={t("devices.accountSharing.friends.empty")} compact />
            ) : (
              <div className="account-sharing-scroll-list">
                {state.friends.map((friend) => {
                  const validExposed = friend.exposedDeviceIds.filter((id) => ownNameById.has(id));
                  return (
                    <div key={friend.friendId} className="account-friend-card">
                      <div className="account-friend-card__top">
                        <span className="account-friend-card__identity">
                          <span
                            className={`vs-status-dot${friend.online ? " vs-status-dot--online" : ""}`}
                            aria-hidden="true"
                          />
                          <strong>{friend.displayName}</strong>
                          <code>{friend.handle}</code>
                        </span>
                        <Switch
                          label={t("devices.accountSharing.friends.allowPushSwitch")}
                          checked={friend.allowPush}
                          onChange={(event) =>
                            controller.handleUpdateFriend(friend.friendId, { allowPush: event.target.checked })
                          }
                        />
                      </div>

                      <div
                        className="account-friend-card__expose"
                        data-empty={validExposed.length === 0 || undefined}
                      >
                        <MultiSelect
                          compact
                          label={t("devices.accountSharing.friends.exposeLabel")}
                          values={validExposed}
                          options={ownDeviceOptions}
                          empty={t("devices.projection.noSelectableDevices")}
                          formatSummary={() => summarizeExposure(validExposed)}
                          search={ownSearch}
                          onValuesChange={(exposedDeviceIds) =>
                            controller.handleUpdateFriend(friend.friendId, { exposedDeviceIds })
                          }
                        />
                      </div>

                      <div className="account-friend-card__foot">
                        <span className="account-friend-card__shared">
                          {t("devices.accountSharing.friends.sharedToMePrefix")}
                          <strong>
                            {friend.sharedDevices.length > 0
                              ? friend.sharedDevices.map((d) => d.name).join(sep)
                              : t("devices.accountSharing.friends.sharedToMeNone")}
                          </strong>
                        </span>
                        <Button
                          compact
                          variant="quiet"
                          aria-label={tf("devices.accountSharing.friends.removeAriaLabel", {
                            name: friend.displayName,
                          })}
                          onClick={() => controller.handleRemoveFriend(friend.friendId, friend.displayName)}
                        >
                          {t("devices.accountSharing.friends.removeAction")}
                        </Button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        ) : null}

        {activeTab === "temp" ? (
          <div className="account-sharing-pane">
            <div className="account-temp-card">
              <div className="account-temp-card__title">{t("devices.accountSharing.temp.issueHeading")}</div>
              <div className="account-temp-issue-grid">
                <div className="account-temp-expose-picker" data-empty={selectedGrantIds.length === 0 || undefined}>
                  <MultiSelect
                    compact
                    label={t("devices.accountSharing.temp.exposeSelectLabel")}
                    values={selectedGrantIds}
                    options={ownDeviceOptions}
                    empty={t("devices.projection.noSelectableDevices")}
                    formatSummary={() => summarizeExposure(selectedGrantIds)}
                    search={ownSearch}
                    onValuesChange={setGrantDeviceIds}
                  />
                </div>
                <Select
                  aria-label={t("devices.accountSharing.temp.ttlAriaLabel")}
                  value={grantTtl}
                  onChange={(event) => setGrantTtl(event.target.value)}
                >
                  <option value="30">{t("devices.accountSharing.temp.ttl30m")}</option>
                  <option value="120">{t("devices.accountSharing.temp.ttl2h")}</option>
                  <option value="1440">{t("devices.accountSharing.temp.ttl24h")}</option>
                </Select>
                <Button
                  compact
                  variant="primary"
                  onClick={() => controller.handleIssueGrant(selectedGrantIds, Number(grantTtl))}
                >
                  {t("devices.accountSharing.temp.generateAction")}
                </Button>
              </div>

              {state.issuedGrants.length > 0 ? (
                <div className="account-temp-rows">
                  {state.issuedGrants.map((grant) => (
                    <div key={grant.grantId} className="account-temp-row">
                      <span className="account-temp-row__summary">
                        <span>{t("devices.accountSharing.temp.issuedRowPrefix")}</span>{" "}
                        <code>{state.handle || t("devices.accountSharing.temp.localAccountFallback")}</code> ·{" "}
                        {t("devices.accountSharing.temp.issuedCodePrefix")}{" "}
                        <strong className="account-temp-code">{grant.code}</strong>{" "}
                        <span className="account-sharing-muted">
                          ({formatRemainingDuration(grant.expiresAtMs)})
                        </span>
                      </span>
                      <div className="account-temp-row__actions">
                        <Button compact variant="quiet" onClick={() => void copyGrant(grant.code)}>
                          {t("devices.accountSharing.temp.copyAction")}
                        </Button>
                        <Button
                          compact
                          variant="quiet"
                          aria-label={tf("devices.accountSharing.temp.revokeAriaLabel", { code: grant.code })}
                          onClick={() => controller.handleRevokeGrant(grant.grantId, grant.code)}
                        >
                          {t("devices.accountSharing.temp.revokeAction")}
                        </Button>
                      </div>
                    </div>
                  ))}
                </div>
              ) : null}
            </div>

            <form
              className="account-temp-card"
              onSubmit={(event) => {
                event.preventDefault();
                if (controller.handleConnectTempSession(tempHandle, tempCode)) {
                  setTempHandle("");
                  setTempCode("");
                }
              }}
            >
              <div className="account-temp-card__title">{t("devices.accountSharing.temp.connectHeading")}</div>
              <div className="account-temp-connect-grid">
                <Input
                  aria-label={t("devices.accountSharing.temp.targetAccountAria")}
                  placeholder={t("devices.accountSharing.temp.targetAccountPlaceholder")}
                  value={tempHandle}
                  maxLength={64}
                  onChange={(event) => setTempHandle(event.target.value)}
                />
                <Input
                  aria-label={t("devices.accountSharing.temp.targetCodeAria")}
                  placeholder={t("devices.accountSharing.temp.targetCodePlaceholder")}
                  value={tempCode}
                  maxLength={19}
                  onChange={(event) => setTempCode(event.target.value)}
                />
                <Button
                  compact
                  variant="secondary"
                  type="submit"
                  disabled={!tempHandle.trim() || !tempCode.trim()}
                >
                  {t("devices.accountSharing.temp.connectAction")}
                </Button>
              </div>

              {state.tempSessions.length > 0 ? (
                <div className="account-temp-rows">
                  {state.tempSessions.map((session) => (
                    <div key={session.sessionId} className="account-temp-row">
                      <span className="account-temp-row__summary">
                        <span className="vs-status-dot vs-status-dot--temp" aria-hidden="true" />
                        <strong>{session.handle}</strong> ·{" "}
                        {tf("devices.accountSharing.temp.sessionDevicesSummary", {
                          names: session.devices.map((d) => d.name).join(sep),
                        })}{" "}
                        <span className="account-sharing-muted">
                          ({formatRemainingDuration(session.expiresAtMs)})
                        </span>
                      </span>
                      <Button
                        compact
                        variant="quiet"
                        type="button"
                        aria-label={tf("devices.accountSharing.temp.endAriaLabel", { handle: session.handle })}
                        onClick={() => controller.handleEndTempSession(session.sessionId, session.handle)}
                      >
                        {t("devices.accountSharing.temp.endAction")}
                      </Button>
                    </div>
                  ))}
                </div>
              ) : null}
            </form>
          </div>
        ) : null}
      </div>
    </Dialog>
  );
}
