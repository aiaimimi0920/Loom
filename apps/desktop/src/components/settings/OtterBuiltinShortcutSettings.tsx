import { Button, Checkbox, Select } from "@neuro/ui";
import { useRef, useState } from "react";
import { useUiText } from "../../i18n/index.ts";
import { actions, effective, globalActions, label, recordKey, textInputStroke, validPolicy, type Action, type Chord } from "../../services/loomApi/shortcutPolicy.ts";
import { ShortcutSlotsEditor } from "./ShortcutSlotsEditor";
import { SettingsSectionIcon } from "./settingsModel";
import { useBuiltinShortcuts } from "./useBuiltinShortcuts";

export function OtterBuiltinShortcutSettings({ baseUrl, online }: { baseUrl: string; online: boolean }) {
  const state = useBuiltinShortcuts(baseUrl, online);
  const { t, tf } = useUiText();
  const [action, setAction] = useState<Action>("capture.region");
  const [invalid, setInvalid] = useState(false);
  const capture = useRef<HTMLButtonElement>(null);
  const p = state.policy, view = state.view;
  const name = (id: Action) => t(`settings.builtin.${id}`);
  function bind(chord: Chord | null) {
    if (!p) return;
    const next = { ...p, bindings: [...p.bindings.filter(b => b.action !== action), { action, chord }] };
    if (!validPolicy(next)) { setInvalid(true); return; }
    setInvalid(false);
    state.edit(next);
  }
  const duplicateNames = new Set(
    state.devices
      .map((d) => d.name)
      .filter((n, idx, arr) => arr.indexOf(n) !== idx),
  );
  const hasStatus = Boolean(
    view || !online || invalid || state.stale || state.tracked || state.error,
  );
  return <section className="settings-general-panel" data-setting-id="otter-builtin-shortcuts" tabIndex={-1}>
    <header className="settings-general-panel__header settings-group-band">
      <span className="settings-group-band__title"><SettingsSectionIcon kind="shortcuts" /><strong>{t("settings.builtin.title")}</strong></span>
      <Button compact variant="quiet" className="settings-panel-header-action" disabled={!online} onClick={() => void state.refresh()}>{t("settings.otterLanguage.refreshStatus")}</Button>
    </header>
    <div className="settings-network-row">
      <div className="settings-network-row__label"><label htmlFor="builtin-device">{t("settings.otterLanguage.targetDeviceTitle")}</label></div>
      <Select id="builtin-device" className="settings-network-row__control" value={state.selected} disabled={!online || state.pending} onChange={e => { state.choose(e.target.value); setInvalid(false); }}>
        <option value="">{t("settings.otterLanguage.selectApprovedDevice")}</option>
        {state.devices.map(d => <option key={d.id} value={d.id}>{duplicateNames.has(d.name) ? `${d.name} (${d.id.slice(0, 8)})` : d.name}</option>)}
      </Select>
    </div>
    {p && <>
      <fieldset disabled={!state.editable} className="settings-category-fieldset">
        <div className="settings-network-row">
          <div className="settings-network-row__label"><label htmlFor="builtin-action">{t("settings.builtin.action")}</label></div>
          <Select id="builtin-action" className="settings-network-row__control" value={action} onChange={e => { setAction(e.target.value as Action); setInvalid(false); }}>
            {actions.map(id => <option key={id} value={id}>{name(id)}</option>)}
          </Select>
        </div>
        <ShortcutSlotsEditor maxSlots={1} captureRef={capture} label={name(action)}
          value={{ keys: [label(effective(p, action)), "", ""], activeSlot: 0, slotCount: 1 }}
          onChange={patch => { if (patch.keys) bind(null); }}
          onCapture={e => {
            if (textInputStroke(e.nativeEvent) || e.key === "Tab" || e.key === "Escape" || ["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
            e.preventDefault(); e.stopPropagation();
            const chord = recordKey(e.nativeEvent);
            if (chord) bind(chord); else setInvalid(true);
          }} />
        <div className="settings-network-row">
          <Checkbox label={t("settings.builtin.suppress")} checked={p.fullscreen.enabled}
            onChange={() => state.edit({ ...p, fullscreen: { ...p.fullscreen, enabled: !p.fullscreen.enabled } })} />
          <Select className="settings-network-row__control" aria-label={t("settings.builtin.scope")} value={p.fullscreen.scope}
            onChange={e => state.edit({ ...p, fullscreen: { ...p.fullscreen, scope: e.target.value === "games_only" ? "games_only" : "all_fullscreen" } })}>
            <option value="games_only">{t("settings.builtin.games")}</option><option value="all_fullscreen">{t("settings.builtin.all")}</option>
          </Select>
        </div>
      </fieldset>
      {state.dirty ? (
        <div className="settings-network-row">
          <span />
          <div className="settings-network-row__actions">
            <Button compact variant="primary" disabled={!state.editable} onClick={() => void state.send()}>{t("settings.builtin.apply")}</Button>
            <Button compact variant="quiet" disabled={state.pending} onClick={state.reset}>{t("settings.builtin.discard")}</Button>
          </div>
        </div>
      ) : null}
    </>}
    <div className="settings-network-row__label" role="status" aria-live="polite" hidden={!hasStatus}>
      {view && <span>{tf("settings.builtin.registered", { state: t(`settings.builtin.${!view.enabled ? "off" : view.suppressed ? "suspended" : "on"}`),
        keys: globalActions.filter((_, i) => view.registered[i]).map(name).join(" / ") || "—", revision: view.revision })}</span>}
      {(!online || (view && !view.active)) && <span>{t("settings.builtin.offline")}</span>}
      {invalid && <span>{t("settings.builtin.invalid")}</span>}
      {state.stale && <span>{t("settings.builtin.stale")}</span>}
      {state.tracked && <span>{t(`settings.builtin.${state.tracked.status}`)} {state.tracked.code}</span>}
      {state.error && <span role="alert">{state.error}</span>}
    </div>
  </section>;
}
