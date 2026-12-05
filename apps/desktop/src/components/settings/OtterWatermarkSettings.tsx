import { useEffect, useRef, useState } from "react";
import { Button, Input, Select, Switch } from "@neuro/ui";
import { invoke } from "@tauri-apps/api/core";
import { useUiText } from "../../i18n/index.ts";
import { withPlacement, type Watermark as Mark } from "./otterWatermarkDraft.ts";

type Snapshot = { mark: Mark; revision: string | null };
const placements = ["tile", "topLeft", "topRight", "bottomLeft", "bottomRight", "bottomCenter"] as const;
// These placeholders are syntax for Otter's export template, not values to resolve in Loom.
const watermarkTokens = {
  date: "{date}", time: "{time}", timestamp: "{timestamp}",
  width: "{width}", height: "{height}", sourceApp: "{sourceApp}",
};

/** Not a device override. The desktop bridge commits one Otter Native profile, not all approved devices. */
export function OtterWatermarkSettings() {
  const { t, tf } = useUiText();
  const key = (part: string) => t(`settings.watermark.${part}`);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [draft, setDraft] = useState<Mark | null>(null);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const generation = useRef(0);
  const run = async (command: string, args?: Record<string, unknown>) => {
    const token = ++generation.current;
    setBusy(true); setError(""); setSaved(false);
    try {
      const next = await invoke<Snapshot>(command, args);
      if (token !== generation.current) return;
      setSnapshot(next); setDraft(next.mark); setSaved(command === "save_otter_watermark");
    } catch (e) {
      if (token === generation.current) setError(String(e));
    } finally {
      if (token === generation.current) setBusy(false);
    }
  };
  useEffect(() => {
    void run("read_otter_watermark");
    return () => { ++generation.current; };
  }, []);
  function change<K extends keyof Mark>(field: K, value: Mark[K]) {
    setDraft(old => old && ({ ...old, [field]: value }));
    setSaved(false);
  }
  const number = (id: string, value: number, min: number, max: number, update: (v: number) => void) => (
    <label key={id}>{key(id)}
      <Input type="number" step={1} required min={min} max={max} value={Number.isFinite(value) ? value : ""}
        onChange={e => update(e.target.valueAsNumber)} />
    </label>
  );
  return <section className="settings-watermark" data-setting-id="otter-watermark" tabIndex={-1} aria-busy={busy}>
    <strong>{key("title")}</strong><p>{key("scope")}</p>
    <form onSubmit={e => {
      e.preventDefault();
      if (draft && snapshot && !busy) void run("save_otter_watermark", { mark: draft, revision: snapshot.revision });
    }}>
      {draft && <fieldset disabled={busy}>
        <label>{key("enabled")}<Switch checked={draft.enabled} onChange={e => change("enabled", e.target.checked)} /></label>
        <label>{key("pattern")}<Input required maxLength={256} value={draft.pattern} onChange={e => change("pattern", e.target.value)} /></label>
        <small>{tf("settings.watermark.tokens", watermarkTokens)}</small>
        <label>{key("position")}<Select value={draft.position} onChange={e => {
          if (snapshot) setDraft(withPlacement(draft, snapshot.mark, Number(e.target.value)));
          setSaved(false);
        }}>
          {placements.map((p, i) => <option key={p} value={i}>{key(p)}</option>)}
        </Select></label>
        <div className="settings-watermark__fields">
          {number("size", draft.size, 8, 96, v => change("size", v))}
          {number("opacity", draft.opacity, 5, 80, v => change("opacity", v))}
          <label>{key("color")}<Input type="color" value={`#${draft.rgb.toString(16).padStart(6, "0")}`} onChange={e => change("rgb", parseInt(e.target.value.slice(1), 16))} /></label>
          {draft.position === 0 && <>
            {number("angle", draft.angle, -45, 45, v => change("angle", v))}
            {number("stepX", draft.step[0], 48, 1000000, v => change("step", [v, draft.step[1]]))}
            {number("stepY", draft.step[1], 48, 1000000, v => change("step", [draft.step[0], v]))}
          </>}
        </div>
      </fieldset>}
      {error && <p role="alert">{error}</p>}
      <div className="settings-watermark__actions">
        <Button type="submit" disabled={!draft || busy || draft === snapshot?.mark}>{key("save")}</Button>
        <Button type="button" disabled={busy} onClick={() => void run("read_otter_watermark")}>{key("reload")}</Button>
        {saved && <span role="status">{key("saved")}</span>}
      </div>
    </form>
  </section>;
}
