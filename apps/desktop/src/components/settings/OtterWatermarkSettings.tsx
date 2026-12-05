import { useEffect, useRef, useState } from "react";
import { Button, Input, Notice, Select, Switch } from "@neuro/ui";
import { invoke } from "@tauri-apps/api/core";
import { useUiText } from "../../i18n/index.ts";
import { pushAppToast } from "../feedback/AppFeedback";
import { withPlacement, type Watermark as Mark } from "./otterWatermarkDraft.ts";

type Snapshot = { mark: Mark; revision: string | null };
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

/** Not a device override. The desktop bridge commits one Otter Native profile, not all approved devices. */
export function OtterWatermarkSettings() {
  const { t, tf } = useUiText();
  const key = (part: string) => t(`settings.watermark.${part}`);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [draft, setDraft] = useState<Mark | null>(null);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");
  const generation = useRef(0);

  const run = async (command: string, args?: Record<string, unknown>) => {
    const token = ++generation.current;
    setBusy(true);
    setError("");
    try {
      const next = await invoke<Snapshot>(command, args);
      if (token !== generation.current) return;
      setSnapshot(next);
      setDraft(next.mark);
      if (command === "save_otter_watermark") {
        pushAppToast({ level: "info", text: key("saved") });
      }
    } catch (e) {
      if (token === generation.current) setError(String(e));
    } finally {
      if (token === generation.current) setBusy(false);
    }
  };

  useEffect(() => {
    void run("read_otter_watermark");
    return () => {
      ++generation.current;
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
            void run("save_otter_watermark", { mark: draft, revision: snapshot.revision });
          }
        }}
      >
        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{key("title")}</strong>
            <span>{key("scope")}</span>
          </div>
          <div className="settings-network-row__actions">
            {isDirty ? (
              <Button compact variant="primary" type="submit" loading={busy} disabled={busy}>
                {key("save")}
              </Button>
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
