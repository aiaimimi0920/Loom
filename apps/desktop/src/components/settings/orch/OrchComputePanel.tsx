// Settings > Loom > Network. Keep these grants out of the ordinary autosaved settings draft.
import { Badge, Button, ConfirmDialog, Field, Input, Notice } from "@neuro/ui";
import { useState } from "react";
import { useUiText } from "../../../i18n/index.ts";
import {
  orchAllowed, orchOrigin, orchPackageIssue, orchPathIssue, orchUpdating,
  type OrchAction, type OrchCommand, type OrchSnapshot,
} from "../../../services/loomApi/orchStatus";
import { localOrchTarget } from "../../../services/loomApi/orchUplink";
import { SettingsGroupBand } from "../settingsModel";
import { OrchOtterControls } from "./OrchOtterControls";
import { useOrchCompute } from "./useOrchCompute";

export function OrchComputePanel({ baseUrl, online }: { baseUrl: string; online: boolean }) {
  const { t } = useUiText();
  const local = localOrchTarget(baseUrl);
  return (
    <section className="settings-general-panel" data-setting-id="loom-orch" tabIndex={-1} aria-label={t("settings.orch.title")}>
      {online && local ? <OrchSession key={baseUrl} baseUrl={baseUrl} /> : (
        <SettingsGroupBand icon="network" title={t("settings.orch.title")}
          action={<Badge tone="neutral">{local ? t("common.offline") : t("settings.orch.error.localOnly")}</Badge>} />
      )}
    </section>
  );
}

function OrchSession({ baseUrl }: { baseUrl: string }) {
  const { t } = useUiText();
  const { view, issue, busy, refresh, submit } = useOrchCompute(baseUrl);
  return <>
    <SettingsGroupBand icon="network" title={t("settings.orch.title")} action={
      issue === "localOnly" ? <Badge tone="neutral">{t("settings.orch.error.localOnly")}</Badge> : (
        <Button compact variant="quiet" disabled={!!busy} loading={busy === "refresh"} onClick={refresh}>
          {t("common.refresh")}
        </Button>
      )
    } />
    {issue ? issue !== "localOnly" && <Notice tone="danger" role="alert">{t(`settings.orch.error.${issue}`)}</Notice>
      : view ? <OrchControls key={JSON.stringify([view.owner, view.status, view.compute?.status, view.compute?.localPlatform, view.compute?.packageConfigured])}
        view={view} busy={busy} submit={submit} />
      : <div className="settings-orch__row" role="status">{t("common.loading")}</div>}
    {view?.owner && !issue && <OrchOtterControls key={JSON.stringify([view.owner, view.status])}
      view={view} busy={busy} submit={submit} />}
  </>;
}

function OrchControls({ view, busy, submit }: {
  view: OrchSnapshot;
  busy?: "refresh" | OrchCommand["kind"];
  submit: (action: OrchAction) => void;
}) {
  const { t, tf } = useUiText();
  const [origin, setOrigin] = useState("");
  const [projects, setProjects] = useState("");
  const [herdr, setHerdr] = useState("");
  const [confirm, setConfirm] = useState<OrchAction>();
  const c = view.compute;
  const windows = c?.localPlatform?.startsWith("windows-");
  const connect = orchAllowed(view, "connect");
  const enable = orchAllowed(view, "compute-enable");
  const audience = view.audience ?? orchOrigin(origin);
  const pathIssue = orchPathIssue(c?.localPlatform ?? "", projects, herdr);
  const fieldIssue = connect && !view.audience && origin && !audience ? "audience" : enable && projects ? pathIssue : undefined;
  const packageIssue = c && orchPackageIssue(c);
  const problem = c?.status === "failed" || c?.update === "failed";
  const issue = fieldIssue ?? packageIssue ?? c?.issue;
  const reconnect = !!view.audience && connect;
  const actionLabel = (kind: OrchAction["kind"]) => t(`settings.orch.action.${kind === "connect" && reconnect ? "reconnect" : kind}`);

  return <>
    <div className="settings-orch__row" role="status">
      <Badge tone={view.status === "connected" ? "success" : view.status === "halted" ? "danger" : "neutral"}>
        {t(`settings.orch.control.${view.status}`)}
      </Badge>
      {c && <Badge tone={c.status === "failed" ? "danger" : c.status === "connected" ? "success" : "neutral"}>
        {t(`settings.orch.compute.${c.status}`)}
      </Badge>}
      {c?.version && <code>{c.version}</code>}
      {c?.herdr && <Badge tone="info">Herdr</Badge>}
      {c?.update && c.update !== "current" && c.status !== "failed" && (
        <Badge tone={problem ? "danger" : orchUpdating(c) ? "info" : "warning"}>{t(`settings.orch.update.${c.update}`)}</Badge>
      )}
      {view.audience && <code>{view.audience}</code>}
    </div>
    {view.status === "unregistered" && (
      <div className="settings-orch__fields">
        <Field label={t("settings.orch.origin")}>
          <Input type="url" autoComplete="off" spellCheck={false} disabled={!!busy} value={origin} placeholder="https://orch.example.com"
            aria-label={t("settings.orch.origin")} onChange={e => setOrigin(e.target.value)} />
        </Field>
      </div>
    )}
    {enable && (
      <div className="settings-orch__fields">
        <Field label={t("settings.orch.projects")}>
          <Input autoComplete="off" spellCheck={false} disabled={!!busy} value={projects} placeholder={windows ? "C:/OrchProjects" : "/srv/projects"}
            aria-label={t("settings.orch.projects")} onChange={e => setProjects(e.target.value)} />
        </Field>
        {windows && <Field label={t("settings.orch.herdr")}>
          <Input autoComplete="off" spellCheck={false} disabled={!!busy} value={herdr} placeholder="C:/OrchPrivate/herdr.toml"
            aria-label={t("settings.orch.herdr")} onChange={e => setHerdr(e.target.value)} />
        </Field>}
      </div>
    )}
    {issue && <Notice tone={problem ? "danger" : "warning"} role="status">{t(`settings.orch.error.${issue}`)}</Notice>}
    {view.status !== "signed_out" && <div className="settings-orch__row settings-orch__actions">
      {connect && <Button compact variant="primary" loading={busy === "connect"} disabled={!!busy || !audience}
        onClick={() => {
          if (!audience) return;
          const action = { kind: "connect", audience } as const;
          if (reconnect) setConfirm(action);
          else submit(action);
        }}>{actionLabel("connect")}</Button>}
      {enable && <Button compact variant="primary" loading={busy === "compute-enable"} disabled={!!busy || !!pathIssue}
        onClick={() => setConfirm({ kind: "compute-enable", projectsRoot: projects, herdrConfig: herdr })}>
        {actionLabel("compute-enable")}
      </Button>}
      {orchAllowed(view, "compute-update") && <Button compact variant="primary" loading={busy === "compute-update"} disabled={!!busy}
        onClick={() => submit({ kind: "compute-update" })}>{actionLabel("compute-update")}</Button>}
      {(["compute-disable", "disconnect"] as const).map(kind => orchAllowed(view, kind) && (
        <Button key={kind} compact variant="quiet" loading={busy === kind} disabled={!!busy}
          onClick={() => setConfirm({ kind })}>{actionLabel(kind)}</Button>
      ))}
    </div>}
    {confirm && orchAllowed(view, confirm.kind) && <ConfirmDialog open dismissOnOutside
      title={actionLabel(confirm.kind)} confirmLabel={actionLabel(confirm.kind)} cancelLabel={t("common.cancel")}
      danger={confirm.kind === "compute-disable" || confirm.kind === "disconnect"}
      description={confirm.kind === "compute-enable"
        ? tf("settings.orch.confirm.enable", { root: confirm.projectsRoot.trim(), origin: view.audience ?? "" })
        : t(`settings.orch.confirm.${confirm.kind}`)}
      onOpenChange={open => { if (!open) setConfirm(undefined); }}
      onConfirm={() => { setConfirm(undefined); submit(confirm); }}>
      {confirm.kind === "compute-enable" && confirm.herdrConfig?.trim() && (
        <div className="settings-orch__config">{t("settings.orch.confirm.herdr")} <code>{confirm.herdrConfig.trim()}</code></div>
      )}
    </ConfirmDialog>}
  </>;
}
