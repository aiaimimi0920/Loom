import { useLayoutEffect, useRef, useState } from "react";
import { Button, Input, Notice, Select, Switch } from "@neuro/ui";
import { invoke } from "@tauri-apps/api/core";
import { useUiText } from "../../i18n/index.ts";
import { pushAppToast } from "../feedback/AppFeedback";
import { withPlacement, type Watermark as Mark } from "./otterWatermarkDraft.ts";
import { readDeviceWatermark, saveDeviceWatermark, watermarkErrorKey, type WatermarkSnapshot as Snapshot } from "../../services/loomApi/otterWatermark.ts";

const placements = ["tile", "topLeft", "topRight", "bottomLeft", "bottomRight", "bottomCenter"] as const;
// These placeholders are syntax for Otter's export template, not values to resolve in Loom.
const watermarkTokens = {
  date: "{date}",
  time: "{time}",
  timestamp: "{timestamp}",
  width: "{width}",
  height: "{height}",
  sourceApp: "{sourceApp}",
};

function marksEqual(a: Mark | null, b: Mark | null): boolean {
  if (!a || !b) return a === b;
  return (
    a.enabled === b.enabled &&
    a.pattern === b.pattern &&
    a.position === b.position &&
    a.size === b.size &&
    a.opacity === b.opacity &&
    a.rgb === b.rgb &&
    a.angle === b.angle &&
    a.step[0] === b.step[0] &&
    a.step[1] === b.step[1]
  );
}

type Target = { id: string; name: string; baseUrl: string; online: boolean };

export function OtterWatermarkSettings({ target }: { target?: Target }) {
  const { t, tf } = useUiText();
  const key = (part: string) => t(`settings.watermark.${part}`);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [draft, setDraft] = useState<Mark | null>(null);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");
  const operation = useRef<AbortController | null>(null);

  const run = async (save?: { mark: Mark; before: Snapshot }) => {
    operation.current?.abort();
    const controller = new AbortController();
    operation.current = controller;
    setBusy(true);
    setError("");
    if (!save) {
      setSnapshot(null);
      setDraft(null);
    }
    try {
      if (target && !target.online) {
        setError(key("offline"));
        return;
      }
      const next = target
        ? save ? await saveDeviceWatermark(target.baseUrl, target.id, save.mark, save.before, controller.signal)
          : await readDeviceWatermark(target.baseUrl, target.id)
        : save ? await invoke<Snapshot>("save_otter_watermark", { mark: save.mark, revision: save.before.revision })
          : await invoke<Snapshot>("read_otter_watermark");
      if (controller.signal.aborted) return;
      setSnapshot(next);
      setDraft(next.mark);
      if (save) {
        pushAppToast({ level: "info", text: key("saved") });
      }
    } catch (e) {
      const reason = watermarkErrorKey(e);
      if (!controller.signal.aborted) setError(reason ? key(reason) : String(e));
    } finally {
      if (!controller.signal.aborted) setBusy(false);
    }
  };

  // The parent keys this form by target/server. Retire the request during
  // unmount, before a response can publish into a different selection.
  useLayoutEffect(() => {
    void run();
    return () => {
      operation.current?.abort();
    };
  }, []);

  function change<K extends keyof Mark>(field: K, value: Mark[K]) {
    setDraft((old) => old && { ...old, [field]: value });
  }

  const miniNumber = (
    shortKey: string,
    ariaKey: string,
    value: number,
    min: number,
    max: number,
    update: (v: number) => void,
  ) => (
    <label className="settings-watermark__mini-field" key={ariaKey}>
      <span>{key(shortKey)}</span>
      <Input
        type="number"
        aria-label={key(ariaKey)}
        step={1}
        required
        min={min}
        max={max}
        value={Number.isFinite(value) ? value : ""}
        onChange={(e) => update(e.target.valueAsNumber)}
      />
    </label>
  );

  const isDirty = Boolean(draft && snapshot && !marksEqual(draft, snapshot.mark));

  return (
    <section
      className="settings-watermark"
      data-setting-id="otter-watermark"
      tabIndex={-1}
      aria-busy={busy}
    >
      <form
        className="settings-watermark__form"
        onSubmit={(e) => {
          e.preventDefault();
          if (draft && snapshot && !busy && isDirty) {
            void run({ mark: draft, before: snapshot });
          }
        }}
      >
        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{key(target ? "title" : "localTitle")}</strong>
            <span>{target ? tf("settings.watermark.deviceScope", { device: target.name }) : key("scope")}</span>
          </div>
          <div className="settings-network-row__actions">
            {isDirty ? (
              <Button compact variant="primary" type="submit" loading={busy} disabled={busy}>
                {key("save")}
              </Button>
            ) : null}
            {target || error ? (
              <Button compact type="button" disabled={busy} onClick={() => void run()}>{key("reload")}</Button>
            ) : null}
            <Switch
              aria-label={key("enabled")}
              checked={Boolean(draft?.enabled)}
              disabled={busy || !draft}
              onChange={(e) => change("enabled", e.target.checked)}
            />
          </div>
        </div>

        {draft ? (
          <fieldset
            className="settings-watermark__details"
            disabled={busy}
            hidden={!draft.enabled}
          >
            <div className="settings-network-row">
              <div className="settings-network-row__label">
                <strong>{key("pattern")}</strong>
                <small>{tf("settings.watermark.tokens", watermarkTokens)}</small>
              </div>
              <div className="settings-watermark__inline-controls">
                <Input
                  className="settings-watermark__pattern-input"
                  aria-label={key("pattern")}
                  required={draft.enabled}
                  maxLength={256}
                  value={draft.pattern}
                  onChange={(e) => change("pattern", e.target.value)}
                />
                <Select
                  className="settings-watermark__placement-select"
                  aria-label={key("position")}
                  value={draft.position}
                  onChange={(e) => {
                    if (snapshot) {
                      setDraft(withPlacement(draft, snapshot.mark, Number(e.target.value)));
                    }
                  }}
                >
                  {placements.map((p, i) => (
                    <option key={p} value={i}>
                      {key(p)}
                    </option>
                  ))}
                </Select>
              </div>
            </div>

            <div className="settings-network-row">
              <div className="settings-network-row__label">
                <strong>{key("styleLabel")}</strong>
              </div>
              <div className="settings-watermark__inline-controls">
                {miniNumber("sizeShort", "size", draft.size, 8, 96, (v) => change("size", v))}
                {miniNumber("opacityShort", "opacity", draft.opacity, 5, 80, (v) =>
                  change("opacity", v),
                )}
                <label className="settings-watermark__color-field" title={key("color")}>
                  <span>{key("color")}</span>
                  <Input
                    type="color"
                    aria-label={key("color")}
                    value={`#${draft.rgb.toString(16).padStart(6, "0")}`}
                    onChange={(e) => change("rgb", parseInt(e.target.value.slice(1), 16))}
                  />
                </label>
              </div>
            </div>

            {draft.position === 0 ? (
              <div className="settings-network-row">
                <div className="settings-network-row__label">
                  <strong>{key("tileSpacingLabel")}</strong>
                </div>
                <div className="settings-watermark__inline-controls">
                  {miniNumber("angleShort", "angle", draft.angle, -45, 45, (v) =>
                    change("angle", v),
                  )}
                  {miniNumber("stepXShort", "stepX", draft.step[0], 48, 1000000, (v) =>
                    change("step", [v, draft.step[1]]),
                  )}
                  {miniNumber("stepYShort", "stepY", draft.step[1], 48, 1000000, (v) =>
                    change("step", [draft.step[0], v]),
                  )}
                </div>
              </div>
            ) : null}
          </fieldset>
        ) : null}

        {error ? (
          <Notice tone="danger" role="alert">
            {error}
          </Notice>
        ) : null}
      </form>
    </section>
  );
}
