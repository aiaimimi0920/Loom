// Owns framework package installation, removal confirmation, and upgrades.
import { Button, DataTable, Dialog, EmptyState, Notice } from "@neuro/ui";
import { useEffect, useRef, useState } from "react";
import { uiText, useUiText } from "../../i18n/index.ts";
import { frameworkFilterLabel, frameworkIdentity, isCatalogFrameworkSlot } from "../../services/artHubUi";
import type { LoomFramework } from "../../services/loomApi";
import type { StudioMessage } from "../app/appShell";

export type FrameworkBusyAction = "install" | "toggle" | "upgrade" | null;

export async function readFrameworkPackageBase64(file: File): Promise<string> {
  if (!file.size) throw new Error(uiText("art.framework.packageEmpty"));
  if (4 * Math.ceil(file.size / 3) + '{"zipBase64":""}'.length > 32 * 1024 * 1024) {
    throw new Error(uiText("art.framework.packageTooLarge"));
  }
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error ?? new Error(uiText("art.framework.packageReadFailed")));
    reader.onload = () => {
      const result = typeof reader.result === "string" ? reader.result : "";
      const separator = result.indexOf(",");
      if (separator < 0 || !result.slice(separator + 1)) {
        reject(new Error(uiText("art.framework.packageEmpty")));
        return;
      }
      resolve(result.slice(separator + 1));
    };
    reader.readAsDataURL(file);
  });
}

export function FrameworkManagementDialog({
  open,
  online,
  frameworks,
  loading,
  busyId,
  busyAction,
  error,
  message,
  onClose,
  onToggle,
  onPackage,
}: {
  open: boolean;
  online: boolean;
  frameworks: LoomFramework[];
  loading: boolean;
  busyId: string | null;
  busyAction: FrameworkBusyAction;
  error: string | null;
  message: StudioMessage | null;
  onClose: () => void;
  onToggle: (framework: LoomFramework) => Promise<void>;
  onPackage: (file: File, framework?: LoomFramework) => Promise<void>;
}) {
  const { t } = useUiText();
  const packageInput = useRef<HTMLInputElement>(null);
  const upgradeTarget = useRef<LoomFramework | undefined>(undefined);
  const [pendingUninstallId, setPendingUninstallId] = useState<string | null>(null);

  useEffect(() => {
    if (!open) setPendingUninstallId(null);
  }, [open]);

  if (!open) return null;

  const disabled = !online || busyAction !== null;
  const choosePackage = (framework?: LoomFramework) => {
    upgradeTarget.current = framework;
    packageInput.current?.click();
  };
  const installCell = (framework: LoomFramework) => {
    const identity = frameworkIdentity(framework);
    const toggleBusy = busyId === identity && busyAction === "toggle";
    const confirmingUninstall = framework.installed && pendingUninstallId === identity;
    return (
      <Button
        type="button"
        loading={toggleBusy}
        disabled={disabled || (!framework.installed && !isCatalogFrameworkSlot(framework))}
        onClick={() => {
          if (framework.installed && !confirmingUninstall) {
            setPendingUninstallId(identity);
            return;
          }
          setPendingUninstallId(null);
          void onToggle(framework);
        }}
      >
        {confirmingUninstall
          ? t("art.framework.confirmUninstall")
          : t(framework.installed ? "art.action.uninstall" : "art.action.install")}
      </Button>
    );
  };
  const upgradeCell = (framework: LoomFramework) => {
    const identity = frameworkIdentity(framework);
    const upgradeBusy = busyId === identity && busyAction === "upgrade";
    return (
      <Button
        type="button"
        loading={upgradeBusy}
        disabled={!framework.installed || disabled}
        onClick={() => choosePackage(framework)}
      >
        {t("art.action.update")}
      </Button>
    );
  };

  return (
    <Dialog
      open={open}
      title={t("art.action.manageFrameworks")}
      className="loom-framework-dialog"
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <input
        hidden
        ref={packageInput}
        type="file"
        accept=".zip,application/zip"
        onChange={(event) => {
          const file = event.currentTarget.files?.[0];
          event.currentTarget.value = "";
          if (file && !disabled) void onPackage(file, upgradeTarget.current);
        }}
      />
      <div>
        <Button type="button" variant="primary" loading={busyAction === "install"}
          disabled={disabled} onClick={() => choosePackage()}>
          {t("art.framework.installZip")}
        </Button>
      </div>
      {error || message ? (
        <div className="n-stack loom-framework-dialog__feedback">
          {error ? <Notice tone="danger">{error}</Notice> : null}
          {message ? <Notice tone={message.kind === "error" ? "danger" : "success"}>{message.text}</Notice> : null}
        </div>
      ) : null}
      <div className="loom-framework-dialog__table" aria-busy={loading}>
        <DataTable
          label={t("art.framework.tableLabel")}
          rows={frameworks}
          getRowKey={frameworkIdentity}
          columns={[
            { key: "identity", header: t("art.framework.column.framework"), rowHeader: true, cell: frameworkFilterLabel },
            { key: "version", header: t("art.framework.column.version"), cell: (framework) => framework.version || "—" },
            { key: "install", header: t("art.framework.column.install"), cell: installCell },
            { key: "upgrade", header: t("art.framework.column.update"), cell: upgradeCell },
          ]}
          empty={
            error ? null : loading ? (
              <Notice>{t("art.framework.loading")}</Notice>
            ) : (
              <EmptyState role="status" title={t("art.framework.empty")} />
            )
          }
        />
      </div>
    </Dialog>
  );
}
