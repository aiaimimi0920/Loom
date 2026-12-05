import { useLayoutEffect, useRef, useState } from "react";
import { Button } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { uploadWallImage, WALL_IMAGE_ACCEPT } from "../../services/loomApi/wallImages.ts";
import type { WallSourceOption } from "../../services/loomApi/wallTypes.ts";
import { pushAppToast } from "../feedback/AppFeedback.tsx";

type WallImageImportProps = {
  baseUrl: string;
  onImported: (source: WallSourceOption) => void;
};

export function WallImageImport(props: WallImageImportProps) {
  // A different daemon owns a different picker and upload, even if the old write has not settled.
  return <WallImagePicker key={props.baseUrl} {...props} />;
}

function WallImagePicker({ baseUrl, onImported }: WallImageImportProps) {
  const { t } = useUiText();
  const filePicker = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const generation = useRef(0);
  const uploading = useRef(false);
  useLayoutEffect(
    () => () => {
      generation.current++;
    },
    [],
  );
  async function upload(file: File) {
    if (uploading.current) return;
    uploading.current = true;
    setBusy(true);
    const ticket = generation.current;
    try {
      const source = await uploadWallImage(baseUrl, file);
      if (ticket === generation.current) onImported(source);
    } catch (error) {
      if (ticket === generation.current)
        pushAppToast({
          level: "error",
          text: error instanceof Error ? error.message : t("devices.wall.image.error.uploadFailed"),
        });
    } finally {
      uploading.current = false;
      if (ticket === generation.current) setBusy(false);
    }
  }
  return (
    <div className="wall-image-import">
      <div className="wall-toolbar">
        <Button loading={busy} onClick={() => filePicker.current?.click()}>
          {t("devices.wall.image.importAction")}
        </Button>
        <input
          ref={filePicker}
          hidden
          type="file"
          accept={WALL_IMAGE_ACCEPT}
          disabled={busy}
          onChange={(event) => {
            const file = event.target.files?.[0];
            event.target.value = "";
            if (file) void upload(file);
          }}
        />
      </div>
    </div>
  );
}
