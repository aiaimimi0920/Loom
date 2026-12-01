// Modal dialog for configuring exposed runtime parameters vs fixed constants on a saved workflow.

import { Button, Dialog } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { OtterCanvasParamExposure } from "./OtterCanvasParamExposure.tsx";
import type { NodeParamGroup } from "./otterCanvasThumbnailModel.ts";

interface OtterCanvasParamsDialogProps {
  open: boolean;
  groups: NodeParamGroup[];
  exposed: Set<string>;
  values: Record<string, string>;
  onExposureChange: (key: string, exposed: boolean) => void;
  onValueChange: (key: string, value: string) => void;
  onClose: () => void;
}

export function OtterCanvasParamsDialog({
  open,
  groups,
  exposed,
  values,
  onExposureChange,
  onValueChange,
  onClose,
}: OtterCanvasParamsDialogProps) {
  const { t } = useUiText();
  if (!open || !groups.length) return null;
  return (
    <Dialog
      open
      title={t("otter.exposure.dialogTitle")}
      className="otter-canvas-params-dialog"
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <div className="otter-canvas-params-dialog__body">
        <OtterCanvasParamExposure
          groups={groups}
          exposed={exposed}
          values={values}
          onExposureChange={onExposureChange}
          onValueChange={onValueChange}
        />
      </div>
      <footer className="n-dialog-actions">
        <Button compact variant="primary" type="button" onClick={onClose}>
          {t("common.confirm")}
        </Button>
      </footer>
    </Dialog>
  );
}
