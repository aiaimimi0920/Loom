// Streamlined MCP credential dialog supporting both direct secret entry and hosted-account reference.
import { Button, Dialog, EmptyState, Notice } from "@neuro/ui";
import { useEffect, useRef, useState } from "react";

import { useUiText } from "../../i18n/index.ts";
import type { LoomMcpServer } from "../../services/loomApi";
import { type SecretInputSourceMode, UnifiedSecretField } from "../account/UnifiedSecretField";
import { useHostedSecretOptions } from "../account/useHostedSecretOptions";

interface SlotDraft {
  mode: SecretInputSourceMode;
  value: string;
  hostedKey: string;
}

export function McpCredentialDialog({
  baseUrl,
  server,
  busy,
  onClose,
  onSave,
}: {
  baseUrl: string;
  server: LoomMcpServer | null;
  busy: boolean;
  onClose: () => void;
  onSave: (values: Record<string, string>, clear: string[]) => Promise<void>;
}) {
  const { t } = useUiText();
  const firstInputRef = useRef<HTMLInputElement | null>(null);
  const [slotDrafts, setSlotDrafts] = useState<Record<string, SlotDraft>>({});
  const [localBusy, setLocalBusy] = useState(false);
  const [localError, setLocalError] = useState("");
  const { hostedAccounts, resolveHostedSecret } = useHostedSecretOptions(baseUrl, Boolean(server));

  useEffect(() => {
    if (!server) return;
    setSlotDrafts({});
    setLocalError("");
  }, [server]);

  if (!server) return null;

  const requirements = server.credentialRequirements || [];
  const effectiveBusy = busy || localBusy;

  const updateSlot = (id: string, patch: Partial<SlotDraft>) => {
    setLocalError("");
    setSlotDrafts((current) => ({
      ...current,
      [id]: {
        mode: current[id]?.mode ?? "direct",
        value: current[id]?.value ?? "",
        hostedKey: current[id]?.hostedKey ?? "",
        ...patch,
      },
    }));
  };

  const canSave = requirements.some((req) => {
    const slot = slotDrafts[req.id];
    if (!slot) return false;
    return slot.mode === "hosted" ? Boolean(slot.hostedKey) : slot.value.trim().length > 0;
  });

  const handleSubmit = async () => {
    if (!canSave || effectiveBusy) return;
    setLocalBusy(true);
    setLocalError("");
    try {
      const resolvedValues: Record<string, string> = {};
      for (const req of requirements) {
        const slot = slotDrafts[req.id];
        if (!slot) continue;
        if (slot.mode === "hosted" && slot.hostedKey) {
          resolvedValues[req.id] = await resolveHostedSecret(slot.hostedKey, req.id);
        } else if (slot.mode === "direct" && slot.value.trim()) {
          resolvedValues[req.id] = slot.value;
        }
      }
      await onSave(resolvedValues, []);
    } catch (failure) {
      setLocalError(failure instanceof Error ? failure.message : t("mcp.toast.credentialsSaveFailed"));
    } finally {
      setLocalBusy(false);
    }
  };

  const handleClearAll = async () => {
    if (effectiveBusy || !requirements.length) return;
    await onSave({}, requirements.map((req) => req.id));
  };

  return (
    <Dialog
      open
      title={server.name || t("mcp.credentials.title")}
      className="loom-mcp-dialog loom-mcp-credential-dialog"
      busy={effectiveBusy}
      initialFocusRef={firstInputRef}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <form
        className="mcp-server-dialog__form"
        onSubmit={(event) => {
          event.preventDefault();
          void handleSubmit();
        }}
      >
        <div className="mcp-server-dialog__scroll">
          {localError ? <Notice tone="danger">{localError}</Notice> : null}
          {requirements.length ? (
            requirements.map((requirement, index) => {
              const slot = slotDrafts[requirement.id] ?? { mode: "direct", value: "", hostedKey: "" };
              return (
                <UnifiedSecretField
                  key={requirement.id}
                  label={requirement.label}
                  mode={slot.mode}
                  value={slot.value}
                  selectedHostedKey={slot.hostedKey}
                  hostedAccounts={hostedAccounts}
                  saved={Boolean(server.credentialBound)}
                  disabled={effectiveBusy}
                  inputRef={index === 0 ? firstInputRef : undefined}
                  onModeChange={(mode) => updateSlot(requirement.id, { mode })}
                  onValueChange={(value) => updateSlot(requirement.id, { value })}
                  onHostedKeyChange={(hostedKey) => updateSlot(requirement.id, { hostedKey })}
                />
              );
            })
          ) : (
            <EmptyState compact title={t("mcp.credentials.empty")} />
          )}
        </div>
        <footer className="mcp-server-dialog__actions mcp-server-dialog__actions--spread">
          <div>
            {server.credentialBound && requirements.length > 0 ? (
              <Button
                compact
                type="button"
                variant="quiet"
                className="mcp-service-row__delete"
                disabled={effectiveBusy}
                onClick={() => void handleClearAll()}
              >
                {t("mcp.credentials.clearShort")}
              </Button>
            ) : null}
          </div>
          <div className="mcp-server-dialog__actions-right">
            <Button variant="quiet" disabled={effectiveBusy} onClick={onClose}>
              {t("mcp.action.cancel")}
            </Button>
            <Button variant="primary" type="submit" loading={effectiveBusy} disabled={!canSave}>
              {t("mcp.action.save")}
            </Button>
          </div>
        </footer>
      </form>
    </Dialog>
  );
}
