// Compact Sticker Receive Policy modal with top-right circular refresh icon and unified footer actions.
import { useEffect, useMemo, useRef, useState } from "react";
import { Button, EmptyState, IconButton, Notice } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import {
  loadProjectionSettings,
  projectionDeviceKey,
  projectionGroupNameError,
  saveProjectionSettings,
  type ProjectionDeviceChoice,
  type ProjectionSettings,
  type ProjectionSettingsView,
} from "../../services/loomApi/projectionSettings.ts";
import { errorMessage } from "../../services/loomApi/transport.ts";
import { ShellIcon } from "../app/appShell";
import { pushAppToast, requestAppConfirmation } from "../feedback/AppFeedback";
import { ProjectionRulesEditor } from "./ProjectionRulesEditor";
import "./ProjectionSettingsPanel.css";

export function ProjectionSettingsPanel({
  baseUrl,
  online,
  extraDevices = [],
}: {
  baseUrl: string;
  online: boolean;
  extraDevices?: readonly ProjectionDeviceChoice[];
}) {
  const { t, tf } = useUiText();
  const [view, setView] = useState<ProjectionSettingsView | null>(null);
  const [selectedDeviceId, setSelectedDeviceId] = useState("");
  const [dirty, setDirty] = useState(false);
  const [busy, setBusy] = useState(false);
  const [operation, setOperation] = useState<"save" | "refresh" | null>(null);
  const generation = useRef(0);
  const running = useRef(false);

  useEffect(() => {
    const current = ++generation.current;
    setView(null);
    setSelectedDeviceId("");
    setDirty(false);
    setBusy(online);
    running.current = online;
    setOperation(online ? "refresh" : null);
    if (online)
      void loadProjectionSettings(baseUrl)
        .then((next) => {
          if (generation.current === current) setView(next);
        })
        .catch((reason: unknown) => {
          if (generation.current === current) pushAppToast({ level: "error", text: errorMessage(reason) });
        })
        .finally(() => {
          if (generation.current === current) {
            running.current = false;
            setBusy(false);
            setOperation(null);
          }
        });
    return () => {
      generation.current++;
    };
  }, [baseUrl, online]);

  async function perform(save: boolean) {
    if (
      !online ||
      running.current ||
      (save && (!view || view.settings.groups.some((group) => projectionGroupNameError(group.name))))
    )
      return;
    const current = generation.current;
    running.current = true;
    setBusy(true);
    setOperation(save ? "save" : "refresh");
    try {
      if (
        !save &&
        dirty &&
        !(await requestAppConfirmation({
          title: t("devices.projectionSettings.confirmRefresh.title"),
          message: t("devices.projectionSettings.confirmRefresh.message"),
          confirmLabel: t("devices.projectionSettings.confirmRefresh.confirm"),
        }))
      )
        return;
      if (generation.current !== current) return;
      if (save && view) {
        const settings = await saveProjectionSettings(baseUrl, view.settings);
        if (generation.current === current) {
          setView({ ...view, settings });
          setDirty(false);
          pushAppToast({ level: "info", text: t("devices.projectionSettings.notice.saved") });
        }
      } else {
        const next = await loadProjectionSettings(baseUrl);
        if (generation.current === current) {
          setView(next);
          setDirty(false);
        }
      }
    } catch (reason) {
      if (generation.current === current)
        pushAppToast({
          level: "error",
          text: tf("devices.projectionSettings.error.unconfirmedDraftKept", { reason: errorMessage(reason) }),
        });
    } finally {
      if (generation.current === current) {
        running.current = false;
        setBusy(false);
        setOperation(null);
      }
    }
  }

  function change(settings: ProjectionSettings) {
    if (!view || busy || !online) return;
    setView({ ...view, settings });
    setDirty(true);
  }

  const mergedDevices = useMemo(() => {
    if (!view) return [];
    const seen = new Set(view.devices.map(projectionDeviceKey));
    const merged = [...view.devices];
    for (const item of extraDevices) {
      const key = projectionDeviceKey(item);
      if (!seen.has(key)) {
        seen.add(key);
        merged.push(item);
      }
    }
    return merged;
  }, [extraDevices, view]);

  const disabled = busy || !online;
  const firstTargetId = view?.devices.find((d) => !d.peerId)?.deviceId ?? view?.settings.rules[0]?.deviceId ?? "";
  const activeDeviceId = selectedDeviceId || firstTargetId;
  const hasCustomRule = Boolean(view?.settings.rules.some((item) => item.deviceId === activeDeviceId));

  return (
    <section
      className="projection-settings"
      aria-label={t("devices.projectionSettings.ariaLabel")}
      aria-busy={busy || undefined}
    >
      <IconButton
        className="projection-settings__refresh-icon"
        variant="quiet"
        compact
        loading={operation === "refresh"}
        disabled={disabled}
        label={t("devices.projectionSettings.refreshAction")}
        onClick={() => void perform(false)}
      >
        <ShellIcon kind="refresh" />
      </IconButton>

      {busy && !view ? <Notice role="status">{t("devices.managed.loading")}</Notice> : null}
      {!busy && !view ? <EmptyState title={t("devices.managed.empty")} compact /> : null}

      {view ? (
        <>
          {view.directoryStatus !== "complete" ? (
            <Notice tone="warning">{t("devices.projectionSettings.partialDirectoryWarning")}</Notice>
          ) : null}
          <ProjectionRulesEditor
            devices={mergedDevices}
            groups={view.settings.groups}
            rules={view.settings.rules}
            selectedDeviceId={activeDeviceId}
            onSelectDeviceId={setSelectedDeviceId}
            disabled={disabled}
            onChange={(rules) => change({ ...view.settings, rules })}
          />
          <div className="loom-device-dialog__actions loom-device-dialog__actions--split projection-settings__footer">
            <Button
              compact
              variant="quiet"
              disabled={disabled || !hasCustomRule}
              onClick={() =>
                change({
                  ...view.settings,
                  rules: view.settings.rules.filter((item) => item.deviceId !== activeDeviceId),
                })
              }
            >
              {t("devices.projectionRules.resetDeviceAction")}
            </Button>
            <Button
              compact
              variant={dirty ? "primary" : "secondary"}
              loading={operation === "save"}
              disabled={
                disabled ||
                !dirty ||
                !view ||
                view.settings.groups.some((group) => !!projectionGroupNameError(group.name))
              }
              onClick={() => void perform(true)}
            >
              {t("devices.projectionSettings.saveAction")}
            </Button>
          </div>
        </>
      ) : null}
    </section>
  );
}
