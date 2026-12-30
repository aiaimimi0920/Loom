// Orchestrates live/frozen canvas state with a full-bleed viewport, single-line toolbar, and modal parameter config.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Notice } from "@neuro/ui";

import { useUiText } from "../../i18n/index.ts";
import {
  buildOtterWorkflowInstantiationGraph,
  buildSubWorkflowYaml,
  buildWorkflowArtBundle,
  connectedNodeIds,
  inferCanvasWorkflowInterface,
  listCanvasWorkflows,
  readCanvasWorkflowSnapshot,
  type CanvasWorkflowSummary,
  type OwnedCanvasSnapshot,
  type OtterCanvasSnapshot,
} from "../../services/otterCanvas.ts";
import {
  deleteCanvasWorkflow,
  instantiateOtterWorkflow,
  renameCanvasWorkflow,
  saveOtterCanvasWorkflow,
  saveWorkflowBundle,
  type LoomToolDefinition,
} from "../../services/loomApi.ts";
import { pushAppToast } from "../feedback/AppFeedback.tsx";
import { OtterCanvasParamsDialog } from "./OtterCanvasParamsDialog.tsx";
import { OtterCanvasRenameDialog } from "./OtterCanvasRenameDialog.tsx";
import { OtterCanvasSurface } from "./OtterCanvasSurface.tsx";
import { OtterCanvasToolbar } from "./OtterCanvasToolbar.tsx";
import {
  buildExposableParams,
  buildNodeParamGroups,
  LIVE_WORKFLOW_ID,
  type WorkflowArtCreationRequest,
} from "./otterCanvasThumbnailModel.ts";
import { useOtterCanvasLiveTarget } from "./useOtterCanvasLiveTarget.ts";
import { useOtterCanvasViewport } from "./useOtterCanvasViewport.ts";

export type { WorkflowArtCreationRequest } from "./otterCanvasThumbnailModel.ts";

interface OtterCanvasThumbnailProps {
  snapshot: OtterCanvasSnapshot | null;
  baseUrl: string;
  error: string | null;
  online?: boolean;
  refreshDefaultCanvas?: () => void;
  tools?: LoomToolDefinition[];
  onCreateWorkflowArt?: (request: WorkflowArtCreationRequest) => void;
}

const EMPTY_TOOLS: LoomToolDefinition[] = [];

const EMPTY_SNAPSHOT: OtterCanvasSnapshot = {
  available: false,
  revision: "empty",
  updatedAt: null,
  workflowId: null,
  bounds: { x: 0, y: 0, width: 0, height: 0 },
  nodes: [],
  edges: [],
  warnings: [],
};

export function OtterCanvasThumbnail(props: OtterCanvasThumbnailProps) {
  // Lists, drafts, selections and in-flight actions all belong to a single daemon.
  return <CanvasWorkspace key={props.baseUrl} {...props} />;
}

function CanvasWorkspace({
  snapshot,
  baseUrl,
  error,
  online = true,
  refreshDefaultCanvas,
  tools = EMPTY_TOOLS,
  onCreateWorkflowArt,
}: OtterCanvasThumbnailProps) {
  const { t, tf } = useUiText();
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [workflows, setWorkflows] = useState<CanvasWorkflowSummary[]>([]);
  const [selectedWorkflow, setSelectedWorkflow] = useState(LIVE_WORKFLOW_ID);
  const [savedSnapshot, setSavedSnapshot] = useState<OwnedCanvasSnapshot | null>(null);
  const [renameDraft, setRenameDraft] = useState<string | null>(null);
  const [paramsOpen, setParamsOpen] = useState(false);
  const [workflowBusy, setWorkflowBusy] = useState(false);
  const [workflowBusyAction, setWorkflowBusyAction] = useState<"desktop" | "art" | null>(null);
  const [exposureDraft, setExposureDraft] = useState<Set<string>>(new Set());
  const [valueDraft, setValueDraft] = useState<Record<string, string>>({});
  const workflowListGeneration = useRef(0);
  const mounted = useRef(false);

  const isLive = selectedWorkflow === LIVE_WORKFLOW_ID;
  const liveTarget = useOtterCanvasLiveTarget({
    baseUrl,
    isLive,
    online,
    refreshDefaultCanvas,
    defaultLiveSnapshot: snapshot,
  });
  const sourceSnapshot = isLive ? liveTarget.effectiveLiveSnapshot :
    savedSnapshot?.owner === selectedWorkflow ? savedSnapshot.snapshot : null;
  const activeSnapshot = sourceSnapshot ?? EMPTY_SNAPSHOT;
  const hasNodes = Boolean(sourceSnapshot?.nodes.length);
  const revision = sourceSnapshot?.revision ?? "empty";

  const refreshWorkflowList = useCallback(() => {
    const generation = ++workflowListGeneration.current;
    void listCanvasWorkflows(baseUrl)
      .then((nextWorkflows) => {
        if (workflowListGeneration.current === generation) setWorkflows(nextWorkflows);
      })
      .catch(() => {
        if (workflowListGeneration.current === generation) setWorkflows([]);
      });
  }, [baseUrl]);

  useEffect(() => {
    mounted.current = true;
    refreshWorkflowList();
    return () => {
      mounted.current = false;
      workflowListGeneration.current += 1;
    };
  }, [refreshWorkflowList]);

  useEffect(() => {
    if (isLive) {
      setSavedSnapshot(null);
      setParamsOpen(false);
      return;
    }
    let cancelled = false;
    void readCanvasWorkflowSnapshot(baseUrl, selectedWorkflow)
      .then((nextSnapshot) => {
        if (!cancelled) setSavedSnapshot({ owner: selectedWorkflow, snapshot: nextSnapshot });
      })
      .catch(() => {
        if (!cancelled) setSavedSnapshot(null);
      });
    return () => {
      cancelled = true;
    };
  }, [baseUrl, isLive, selectedWorkflow]);

  useEffect(() => {
    setSelectedNodeId(null);
  }, [liveTarget.selectedLiveTarget, revision, selectedWorkflow]);

  const highlighted = useMemo(
    () =>
      isLive
        ? connectedNodeIds(activeSnapshot, selectedNodeId)
        : new Set<string>(selectedNodeId ? [selectedNodeId] : []),
    [activeSnapshot, isLive, selectedNodeId],
  );
  const paramGroups = useMemo(
    () => isLive ? [] : buildNodeParamGroups(activeSnapshot, tools),
    [activeSnapshot, isLive, tools],
  );
  const { paramValues, exposedParams, totalParamCount } = useMemo(() => {
    const values: Record<string, string> = {};
    const exposed = new Set<string>();
    let count = 0;
    for (const group of paramGroups) {
      for (const row of group.rows) {
        values[row.key] = valueDraft[row.key] ?? row.currentValue;
        if (exposureDraft.has(row.key)) exposed.add(row.key);
        count += 1;
      }
    }
    return { paramValues: values, exposedParams: exposed, totalParamCount: count };
  }, [paramGroups, valueDraft, exposureDraft]);

  const onNodeSelect = useCallback((nodeId: string) => {
    setSelectedNodeId((current) => (current === nodeId ? null : nodeId));
  }, []);
  const canvasViewport = useOtterCanvasViewport({
    snapshot: activeSnapshot,
    hasNodes,
    revision,
    selectedWorkflow: isLive ? `${LIVE_WORKFLOW_ID}:${liveTarget.selectedLiveTarget}` : selectedWorkflow,
    onNodeSelect,
  });

  const currentWorkflowName = workflows.find((workflow) => workflow.id === selectedWorkflow)?.name ?? selectedWorkflow;

  const saveAsWorkflow = async () => {
    const liveSnapshot = liveTarget.effectiveLiveSnapshot;
    if (!liveSnapshot || !selectedNodeId || !highlighted.size) return;
    const workflowId = `otter-pipeline-${selectedNodeId.slice(0, 8)}`;
    setSaving(true);
    try {
      try {
        await saveOtterCanvasWorkflow(baseUrl, {
          workflowId,
          selectedNodeId,
          workflowName: workflowId,
          target: liveTarget.selectedLiveTarget,
        });
      } catch (saveError) {
        if (!mounted.current) return;
        const message = saveError instanceof Error ? saveError.message : String(saveError);
        if (!message.includes("/v1/hook-bridge/canvas/workflows/") || !message.includes("HTTP 404")) {
          throw saveError;
        }
        const yaml = buildSubWorkflowYaml(liveSnapshot, highlighted, workflowId);
        await saveWorkflowBundle(baseUrl, { id: workflowId }, yaml);
      }
      if (!mounted.current) return;
      pushAppToast({
        level: "info",
        text: tf("otter.canvas.workflowSaved", { workflowId, count: highlighted.size }),
      });
      refreshWorkflowList();
      handleWorkflowChange(workflowId);
    } catch (saveError) {
      if (!mounted.current) return;
      pushAppToast({
        level: "error",
        text: saveError instanceof Error ? saveError.message : t("otter.canvas.saveWorkflowFailed"),
      });
    } finally {
      setSaving(false);
    }
  };

  const deleteSelectedWorkflow = async () => {
    if (isLive) return;
    const target = selectedWorkflow;
    setWorkflowBusy(true);
    try {
      await deleteCanvasWorkflow(baseUrl, target);
      if (!mounted.current) return;
      handleWorkflowChange(LIVE_WORKFLOW_ID);
      refreshWorkflowList();
    } catch {
      // Preserve the selected workflow when the daemon rejects deletion.
    } finally {
      setWorkflowBusy(false);
    }
  };

  const submitRename = async () => {
    const name = (renameDraft ?? "").trim();
    if (isLive || !name) {
      setRenameDraft(null);
      return;
    }
    const target = selectedWorkflow;
    setWorkflowBusy(true);
    try {
      await renameCanvasWorkflow(baseUrl, target, name);
      if (mounted.current) refreshWorkflowList();
    } catch {
      // A later refresh keeps the last confirmed daemon name.
    } finally {
      setWorkflowBusy(false);
      setRenameDraft(null);
    }
  };

  const addWorkflowToDesktop = async () => {
    if (isLive || !hasNodes) return;
    setWorkflowBusy(true);
    setWorkflowBusyAction("desktop");
    try {
      const graph = buildOtterWorkflowInstantiationGraph(activeSnapshot, baseUrl);
      await instantiateOtterWorkflow(baseUrl, {
        ...graph,
        mode: "reference",
        workflowId: selectedWorkflow,
      });
      if (!mounted.current) return;
      pushAppToast({
        level: "info",
        text: tf("otter.interface.addedToDesktop", { name: currentWorkflowName }),
      });
    } catch (actionError) {
      if (!mounted.current) return;
      pushAppToast({
        level: "error",
        text: actionError instanceof Error ? actionError.message : t("otter.interface.addToDesktopFailed"),
      });
    } finally {
      setWorkflowBusy(false);
      setWorkflowBusyAction(null);
    }
  };

  const addWorkflowAsArt = async () => {
    if (isLive || !hasNodes) return;
    if (!onCreateWorkflowArt) {
      pushAppToast({ level: "error", text: t("otter.interface.artCreatorUnavailable") });
      return;
    }
    if (!inferCanvasWorkflowInterface(activeSnapshot).inputs.length) {
      pushAppToast({ level: "error", text: t("otter.interface.missingInputImage") });
      return;
    }
    setWorkflowBusy(true);
    setWorkflowBusyAction("art");
    try {
      const { yaml, tool } = buildWorkflowArtBundle({
        snapshot: activeSnapshot,
        workflowId: selectedWorkflow,
        workflowName: currentWorkflowName,
        params: buildExposableParams(paramGroups),
        exposed: exposedParams,
        values: paramValues,
      });
      await saveWorkflowBundle(baseUrl, { id: selectedWorkflow }, yaml);
      if (mounted.current) onCreateWorkflowArt({ workflowId: selectedWorkflow, workflowName: currentWorkflowName, tool });
    } catch (actionError) {
      if (!mounted.current) return;
      pushAppToast({
        level: "error",
        text: actionError instanceof Error ? actionError.message : t("otter.interface.addAsArtFailed"),
      });
    } finally {
      setWorkflowBusy(false);
      setWorkflowBusyAction(null);
    }
  };

  const handleWorkflowChange = (workflowId: string) => {
    setSelectedNodeId(null);
    setParamsOpen(false);
    setRenameDraft(null);
    setValueDraft({});
    setExposureDraft(new Set());
    setSavedSnapshot(null);
    setSelectedWorkflow(workflowId);
  };
  const handleExposureChange = (key: string, exposed: boolean) => {
    setExposureDraft((previous) => {
      const next = new Set(previous);
      if (exposed) next.add(key);
      else next.delete(key);
      return next;
    });
  };
  const handleValueChange = (key: string, value: string) => {
    setValueDraft((previous) => ({ ...previous, [key]: value }));
  };

  const showOfflineNotice = isLive && liveTarget.isDefaultTarget && Boolean(error && !snapshot);

  return (
    <section
      className={`otter-canvas-thumbnail${showOfflineNotice ? " otter-canvas-thumbnail--with-notice" : ""}`}
      data-testid="otter-canvas-thumbnail"
      data-revision={revision}
    >
      <OtterCanvasToolbar
        workflows={workflows}
        selectedWorkflow={selectedWorkflow}
        isLive={isLive}
        liveDevices={liveTarget.liveDevices}
        liveDesktops={liveTarget.liveDesktops}
        selectedLiveTarget={liveTarget.selectedLiveTarget}
        hasNodes={hasNodes}
        selectedCount={selectedNodeId ? highlighted.size : 0}
        paramCount={totalParamCount}
        exposedCount={exposedParams.size}
        workflowBusy={workflowBusy}
        workflowBusyAction={workflowBusyAction}
        saving={saving}
        canSave={Boolean(selectedNodeId && highlighted.size)}
        saveLabel={t("otter.canvas.saveWorkflow")}
        onWorkflowChange={handleWorkflowChange}
        onLiveTargetChange={(id) => { setSelectedNodeId(null); liveTarget.setSelectedLiveTarget(id); }}
        onRename={() => setRenameDraft(currentWorkflowName)}
        onDelete={() => void deleteSelectedWorkflow()}
        onSave={() => void saveAsWorkflow()}
        onOpenParams={() => setParamsOpen(true)}
        onAddToDesktop={() => void addWorkflowToDesktop()}
        onAddAsArt={() => void addWorkflowAsArt()}
      />
      {showOfflineNotice ? <Notice tone="danger">{error}</Notice> : null}
      <OtterCanvasSurface
        snapshot={activeSnapshot}
        layout={canvasViewport.sceneLayout}
        sceneTransform={canvasViewport.sceneTransform}
        baseUrl={baseUrl}
        surfaceWidth={canvasViewport.surfaceWidth}
        surfaceHeight={canvasViewport.surfaceHeight}
        viewport={canvasViewport.viewport}
        hasNodes={hasNodes}
        isPanning={canvasViewport.isPanning}
        selectedNodeId={selectedNodeId}
        highlighted={highlighted}
        showMinimap={canvasViewport.showMinimap}
        minimap={canvasViewport.minimap}
        surfaceRef={canvasViewport.surfaceRef}
        minimapRef={canvasViewport.minimapRef}
        onWheel={canvasViewport.handleWheel}
        onPointerDown={canvasViewport.handlePointerDown}
        onMinimapPointerDown={canvasViewport.handleMinimapPointerDown}
        onKeyDown={canvasViewport.handleSurfaceKeyDown}
        onSelect={canvasViewport.handleNodeSelect}
        onZoomIn={canvasViewport.zoomIn}
        onZoomOut={canvasViewport.zoomOut}
        onResetZoom={canvasViewport.resetViewport}
        onToggleMinimap={canvasViewport.toggleMinimap}
      />
      <OtterCanvasParamsDialog
        open={paramsOpen}
        groups={paramGroups}
        exposed={exposedParams}
        values={paramValues}
        onExposureChange={handleExposureChange}
        onValueChange={handleValueChange}
        onClose={() => setParamsOpen(false)}
      />
      {renameDraft !== null ? (
        <OtterCanvasRenameDialog
          value={renameDraft}
          busy={workflowBusy}
          onChange={setRenameDraft}
          onClose={() => setRenameDraft(null)}
          onSubmit={() => void submitRename()}
        />
      ) : null}
    </section>
  );
}
