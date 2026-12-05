import { useLayoutEffect, useRef, useState } from "react";
import { Button, Input, Notice, Select, Switch } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { pushAppToast } from "../feedback/AppFeedback";
import { withPlacement, type Watermark as Mark } from "./otterWatermarkDraft.ts";
import { listWatermarkTargetIds, loadWatermarkTargets, marksEqual, saveWatermarkTargets } from "./otterWatermarkTargets.ts";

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

export function OtterWatermarkSettings({ baseUrl, online, target }: {
  baseUrl: string;
  online: boolean;
  target?: { id: string; name: string };
}) {
  const { t, tf } = useUiText();
  const key = (part: string) => t(`settings.watermark.${part}`);
  const [devices, setDevices] = useState<Awaited<ReturnType<typeof loadWatermarkTargets>>>([]);
  const [draft, setDraft] = useState<Mark | null>(null);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");
  const [needsReload, setNeedsReload] = useState(false);
  const operation = useRef<AbortController | null>(null);
  const baseline = devices.find((device) => device.snapshot)?.snapshot?.mark;
  const unreadable = devices.filter((device) => !device.snapshot).length;
  const differs = (mark: Mark) => devices.some(({ snapshot }) => snapshot && !marksEqual(mark, snapshot.mark));
  const canSave = draft && !needsReload && differs(draft);

  const run = async (save?: Mark) => {
    operation.current?.abort();
    const controller = new AbortController();
    operation.current = controller;
    setBusy(true);
    setError("");
    if (!save) {
      setDevices([]);
      setDraft(null);
      setNeedsReload(false);
    }
    try {
      if (!online) {
        setError(key("offline"));
        return;
      }
      const pairedIds = await listWatermarkTargetIds(baseUrl);
      controller.signal.throwIfAborted();
      if (target && !pairedIds.includes(target.id)) {
        if (save) setNeedsReload(true);
        setError(key("unpaired"));
        return;
      }
      const ids = target ? [target.id] : pairedIds;
      if (save && (ids.length !== devices.length || ids.some((id, i) => id !== devices[i].id))) {
        setNeedsReload(true);
        setError(key("targetsChanged"));
        return;
      }
      if (!ids.length) {
        setError(key("noTargets"));
        return;
      }
      const next = save
        ? await saveWatermarkTargets(baseUrl, devices, save, controller.signal)
        : await loadWatermarkTargets(baseUrl, ids);
      controller.signal.throwIfAborted();
      if (save) {
        const confirmed = next.filter((device) => device.snapshot).length;
        if (confirmed === next.length && next[0].snapshot) {
          setDevices(next);
          setDraft(next[0].snapshot.mark);
          pushAppToast({ level: "info", text: target ? key("saved")
            : tf("settings.watermark.broadcastSaved", { confirmed }) });
        } else {
          setNeedsReload(true);
          setError(target ? key(next[0].error ?? "unconfirmed")
            : tf("settings.watermark.broadcastUnconfirmed", { confirmed, unconfirmed: next.length - confirmed }));
        }
      } else {
        setDevices(next);
        setDraft(next.find((device) => device.snapshot)?.snapshot?.mark ?? null);
        if (target && next[0].error) setError(key(next[0].error));
      }
    } catch {
      if (!controller.signal.aborted) {
        setError(key("targetListUnavailable"));
      }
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
          if (draft && !busy && canSave) {
            void run(draft);
          }
        }}
      >
        <div className="settings-network-row">
          <div className="settings-network-row__label">
            <strong>{key("title")}</strong>
            <span>{target ? tf("settings.watermark.deviceScope", { device: target.name }) : key("broadcastScope")}</span>
          </div>
          <div className="settings-network-row__actions">
            {canSave ? (
              <Button compact variant="primary" type="submit" loading={busy} disabled={busy}>
                {key(target ? "save" : "broadcastSave")}
              </Button>
            ) : null}
            <Button compact type="button" disabled={busy} onClick={() => void run()}>{key("reload")}</Button>
            <Switch
              aria-label={key("enabled")}
              checked={Boolean(draft?.enabled)}
              disabled={busy || needsReload || !draft}
              onChange={(e) => change("enabled", e.target.checked)}
            />
          </div>
        </div>

        {!target && !error && !busy && unreadable > 0 ? (
          <Notice tone="warning" role="status">
            {tf("settings.watermark.broadcastUnreadable", { count: unreadable })}
          </Notice>
        ) : null}
        {!target && !error && !busy && baseline && differs(baseline) ? (
          <Notice tone="warning" role="status">{key("broadcastMixed")}</Notice>
        ) : null}

        {draft ? (
          <fieldset
            className="settings-watermark__details"
            disabled={busy || needsReload}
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
                    if (baseline) {
                      setDraft(withPlacement(draft, baseline, Number(e.target.value)));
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
