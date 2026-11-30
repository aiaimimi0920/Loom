import type { WallState } from "../../services/loomApi/wallTypes.ts";
import { Badge, Button, EmptyState } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { wallOutputStatus } from "./WallPresentationControls.tsx";

export function WallEndpointList({
  state,
  disabled,
  identify,
}: {
  state: WallState;
  disabled: boolean;
  identify: (endpointId: string) => Promise<void>;
}) {
  const { t, tf } = useUiText();
  return (
    <section aria-label={t("devices.wall.endpoints.ariaLabel")}>
      {!state.endpoints.length ? (
        <div className="loom-device-sheet__empty">
          <EmptyState title={t("devices.wall.endpoints.empty")} compact />
        </div>
      ) : (
        <div className="wall-endpoints">
          {state.endpoints.map((status) => {
            const { endpoint, online, identification } = status;
            const wall = state.layouts.find((layout) =>
              layout.tiles.some((tile) => tile.endpointId === endpoint.endpointId),
            );
            const control = state.presentations?.find((p) => p.wallId === wall?.wallId);
            return (
              <div className="wall-endpoint" key={endpoint.endpointId} data-endpoint-id={endpoint.endpointId}>
                <div className="wall-endpoint__meta">
                  <div className="wall-endpoint-status">
                    <strong>{endpoint.display?.name ?? endpoint.outputId}</strong>
                    <Badge tone={online ? "success" : "neutral"}>
                      {online ? t("devices.status.online") : t("devices.status.offline")}
                    </Badge>
                    <span>
                      {endpoint.pixelSize.width} × {endpoint.pixelSize.height}
                    </span>
                    <span className="n-muted">
                      {endpoint.deviceId} / {endpoint.outputId}
                    </span>
                  </div>
                  <span className="n-muted">
                    {tf("devices.wall.endpoints.capabilities", {
                      render: endpoint.renderModes.join(" / "),
                      input: endpoint.inputCapabilities.join(" / ") || t("devices.common.none"),
                    })}
                    {" · "}
                    {tf("devices.wall.endpoints.scheduling", {
                      status: endpoint.scheduledPresentation
                        ? t("devices.wall.endpoints.schedulingSupported")
                        : t("devices.wall.endpoints.schedulingUndeclared"),
                    })}
                    {status.scene
                      ? tf("devices.wall.endpoints.sceneStatus", {
                          revision: status.scene.revision,
                          state:
                            status.scene.appliedAtMs !== null
                              ? t("devices.wall.endpoints.sceneCommitted")
                              : status.scene.prepared
                                ? t("devices.wall.endpoints.scenePrepared")
                                : t("devices.wall.endpoints.scenePreparing"),
                        })
                      : ""}
                    {status.scene?.clockUncertaintyMs != null
                      ? tf("devices.wall.endpoints.clockUncertainty", { ms: status.scene.clockUncertaintyMs })
                      : ""}
                  </span>
                </div>
                <div className="wall-endpoint-action">
                  <Badge tone={control ? "warning" : "neutral"}>
                    {wall ? wallOutputStatus(wall, control, status) : t("devices.wall.endpoints.unassigned")}
                  </Badge>
                  {wall && <code>{wall.wallId}</code>}
                  <Button
                    compact
                    aria-label={tf("devices.wall.endpoints.identifyAriaLabel", {
                      name: endpoint.display?.name ?? endpoint.outputId,
                    })}
                    disabled={disabled || !online || !endpoint.display?.canIdentify || Boolean(control || identification)}
                    onClick={() => void identify(endpoint.endpointId)}
                  >
                    {t("devices.wall.endpoints.identifyAction")}
                  </Button>
                  {(identification || !endpoint.display?.canIdentify || control) && (
                    <span className="n-muted" role="status">
                      {identification
                        ? tf("devices.wall.endpoints.identifyingStatus", {
                            state: identification.applied
                              ? t("devices.wall.endpoints.identifyingActive")
                              : t("devices.wall.endpoints.identifyingWaiting"),
                            seconds: Math.ceil(identification.remainingMs / 1000),
                          })
                        : !endpoint.display?.canIdentify
                          ? t("devices.wall.endpoints.cannotIdentify")
                          : t("devices.wall.endpoints.resumeBeforeIdentify")}
                    </span>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
