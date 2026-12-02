// Compact single-line studio toolbar for switching live desktop / saved workflows and primary actions.

import { Badge, Button, Select } from "@neuro/ui";
import { useLayoutEffect, useRef } from "react";
import { useUiText } from "../../i18n/index.ts";
import {
  DEFAULT_LIVE_CANVAS_TARGET,
  type CanvasWorkflowSummary,
  type OtterCanvasDesktopSource,
  type OtterCanvasDeviceSource,
} from "../../services/otterCanvas.ts";
import { LIVE_WORKFLOW_ID } from "./otterCanvasThumbnailModel.ts";

const EMPTY_DEVICES: readonly OtterCanvasDeviceSource[] = [];
const EMPTY_DESKTOPS: readonly OtterCanvasDesktopSource[] = [];

interface OtterCanvasToolbarProps {
  workflows: CanvasWorkflowSummary[];
  selectedWorkflow: string;
  isLive: boolean;
  liveDevices?: readonly OtterCanvasDeviceSource[];
  liveDesktops?: readonly OtterCanvasDesktopSource[];
  selectedLiveTarget?: string;
  hasNodes: boolean;
  selectedCount: number;
  paramCount: number;
  exposedCount: number;
  workflowBusy: boolean;
  workflowBusyAction: "desktop" | "art" | null;
  saving: boolean;
  canSave: boolean;
  saveLabel?: string;
  onWorkflowChange: (workflowId: string) => void;
  onLiveTargetChange?: (targetId: string) => void;
  onRename: () => void;
  onDelete: () => void;
  onSave: () => void;
  onOpenParams: () => void;
  onAddToDesktop: () => void;
  onAddAsArt: () => void;
}

export function OtterCanvasToolbar({
  workflows,
  selectedWorkflow,
  isLive,
  liveDevices = EMPTY_DEVICES,
  liveDesktops = EMPTY_DESKTOPS,
  selectedLiveTarget = DEFAULT_LIVE_CANVAS_TARGET,
  hasNodes,
  selectedCount,
  paramCount,
  exposedCount,
  workflowBusy,
  workflowBusyAction,
  saving,
  canSave,
  saveLabel,
  onWorkflowChange,
  onLiveTargetChange,
  onRename,
  onDelete,
  onSave,
  onOpenParams,
  onAddToDesktop,
  onAddAsArt,
}: OtterCanvasToolbarProps) {
  const { t, tf } = useUiText();
  const resolvedSaveLabel = saveLabel ?? t("otter.canvas.saveWorkflow");
  const workflowSelect = useRef<HTMLSelectElement>(null);
  const focusAfterDelete = useRef(false);

  useLayoutEffect(() => {
    if (workflowBusy || !focusAfterDelete.current) return;
    focusAfterDelete.current = false;
    if (isLive) workflowSelect.current?.focus();
  }, [isLive, workflowBusy]);

  return (
    <div className="otter-canvas-toolbar">
      <div className="otter-canvas-toolbar__source">
        <div className="otter-canvas-workflow-select">
          <Select
            ref={workflowSelect}
            compact
            aria-label={t("otter.toolbar.workflowLabel")}
            value={selectedWorkflow}
            disabled={saving || workflowBusy}
            onChange={(event) => {
              focusAfterDelete.current = false;
              onWorkflowChange(event.target.value);
            }}
          >
            <option value={LIVE_WORKFLOW_ID}>{t("otter.toolbar.liveSync")}</option>
            {workflows.map((workflow) => (
              <option key={workflow.id} value={workflow.id}>
                {tf("otter.toolbar.workflowOption", { name: workflow.name, count: workflow.nodeCount })}
              </option>
            ))}
          </Select>
        </div>
        {isLive && (liveDevices.length > 0 || liveDesktops.length > 0) ? (
          <div className="otter-canvas-target-select">
            <Select
              compact
              aria-label={t("otter.toolbar.targetLabel")}
              value={selectedLiveTarget}
              disabled={saving}
              onChange={(event) => onLiveTargetChange?.(event.target.value)}
            >
              {liveDevices.length > 0 ? (
                <optgroup label={t("otter.toolbar.devicesGroup")}>
                  {liveDevices.map((device) => (
                    <option key={device.id} value={device.id}>
                      {device.isLocal
                        ? tf("otter.toolbar.localDeviceOption", { name: device.name })
                        : device.online
                          ? device.name
                          : tf("otter.toolbar.offlineDeviceOption", { name: device.name })}
                    </option>
                  ))}
                </optgroup>
              ) : null}
              {liveDesktops.length > 0 ? (
                <optgroup label={t("otter.toolbar.desktopsGroup")}>
                  {liveDesktops.map((desktop) => (
                    <option key={desktop.id} value={desktop.id}>
                      {desktop.name}
                    </option>
                  ))}
                </optgroup>
              ) : null}
            </Select>
          </div>
        ) : null}
        {!isLive ? (
          <div className="otter-canvas-workflow-actions">
            <Button compact variant="quiet" onClick={onRename} disabled={workflowBusy}>
              {t("common.rename")}
            </Button>
            <Button
              compact
              variant="quiet"
              className="otter-canvas-toolbar__delete"
              onClick={() => {
                focusAfterDelete.current = true;
                onDelete();
              }}
              disabled={workflowBusy}
            >
              {t("common.delete")}
            </Button>
          </div>
        ) : null}
      </div>

      <div className="otter-canvas-toolbar__controls">
        {isLive ? (
          <>
            {selectedCount > 0 ? (
              <Badge tone="neutral">
                {tf("otter.toolbar.selectedCount", { count: selectedCount })}
              </Badge>
            ) : null}
            {hasNodes ? (
              <Button
                compact
                variant="primary"
                className="otter-canvas-save-workflow"
                loading={saving}
                onClick={onSave}
                disabled={saving || !canSave}
              >
                {resolvedSaveLabel}
              </Button>
            ) : null}
          </>
        ) : (
          <>
            {paramCount > 0 ? (
              <Button compact variant="quiet" onClick={onOpenParams} disabled={workflowBusy}>
                {exposedCount > 0
                  ? tf("otter.toolbar.paramsExposed", { count: exposedCount })
                  : t("otter.toolbar.params")}
              </Button>
            ) : null}
            <Button
              compact
              onClick={onAddToDesktop}
              disabled={workflowBusy || !hasNodes}
              loading={workflowBusyAction === "desktop"}
            >
              {t("otter.interface.addToDesktop")}
            </Button>
            <Button
              compact
              variant="primary"
              onClick={onAddAsArt}
              disabled={workflowBusy || !hasNodes}
              loading={workflowBusyAction === "art"}
            >
              {t("otter.interface.addAsArt")}
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
