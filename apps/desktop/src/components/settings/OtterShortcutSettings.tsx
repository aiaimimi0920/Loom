// Complete 5-domain 2-column Otter shortcut catalog with category filter pills, inline keycap triggers, and Reset.
import { useState } from "react";
import { Button, IconButton, Tab, TabList, TabsRoot } from "@neuro/ui";
import { useUiText } from "../../i18n/index.ts";
import { DEFAULT_LOOM_SETTINGS } from "../../services/loomApi";
import { pushAppToast } from "../feedback/AppFeedback";
import {
  OTTER_SHORTCUT_CATEGORIES,
  OTTER_UNIFIED_SHORTCUTS,
  type OtterCatalogShortcutItem,
  type OtterShortcutCategoryId,
} from "./otterShortcutCatalog";
import { ShortcutKeySequence, splitShortcutAlternatives } from "./settingsModel";
import type { useOtterTargetSettings } from "./useOtterTargetSettings";
import type { useSettingsPanelController } from "./useSettingsPanelController";

const ORDERED_SECTION_IDS: readonly Exclude<OtterShortcutCategoryId, "all">[] = [
  "capture",
  "sticker",
  "annotate",
  "edit",
  "art",
];

export function OtterShortcutSettings({
  controller,
  targetState,
}: {
  controller: ReturnType<typeof useSettingsPanelController>;
  targetState?: ReturnType<typeof useOtterTargetSettings>;
}) {
  const { t, tf } = useUiText();
  const [activeCat, setActiveCat] = useState<OtterShortcutCategoryId>("all");
  const {
    availableArtToolById,
    availableArtTools,
    draft,
    openShortcutEditor,
    openQuickBindingEditor,
    resolveShortcutKeys,
    setDraft,
  } = controller;

  const sectionsToRender = activeCat === "all" ? ORDERED_SECTION_IDS : [activeCat];

  const handleResetAll = () => {
    setDraft((current) => ({
      ...current,
      shortcuts: { ...DEFAULT_LOOM_SETTINGS.shortcuts },
    }));
    void targetState?.resetPolicyBindings();
    pushAppToast({ level: "info", text: t("settings.shortcuts.resetDefaultsToast") });
  };

  const renderStandardCell = (item: OtterCatalogShortcutItem) => {
    const resolved = resolveShortcutKeys(item).filter(Boolean);
    return (
      <div className="otter-shortcut-cell" key={item.id}>
        <span className="otter-shortcut-cell__label">{item.label}</span>
        {item.sourceId ? (
          <Button
            compact
            variant="quiet"
            className="otter-shortcut-row__keys"
            aria-label={tf("settings.shortcuts.editShortcutAria", { label: item.label })}
            onClick={() => openShortcutEditor(item)}
          >
            {resolved.length > 0 ? (
              <ShortcutKeySequence shortcuts={resolved} />
            ) : (
              <span className="otter-shortcut-cell__unset">{t("settings.shortcuts.notSet")}</span>
            )}
          </Button>
        ) : (
          <span
            className="otter-shortcut-row__keys otter-shortcut-row__keys--fixed"
            aria-label={tf("settings.shortcuts.gestureAria", { label: item.label })}
          >
            <ShortcutKeySequence shortcuts={item.keys} />
          </span>
        )}
      </div>
    );
  };

  return (
    <div className="otter-shortcut-groups" data-setting-id="otter-shortcuts" tabIndex={-1}>
      <div className="otter-shortcut-toolbar">
        <TabsRoot
          className="otter-shortcut-filter-root"
          value={activeCat}
          onValueChange={(next) => setActiveCat(next as OtterShortcutCategoryId)}
        >
          <TabList className="otter-shortcut-filter-tabs" label={t("settings.sections.shortcuts")}>
            {OTTER_SHORTCUT_CATEGORIES.map((cat) => (
              <Tab key={cat.id} value={cat.id} onClick={() => setActiveCat(cat.id)}>
                <span>{t(cat.labelKey)}</span>
              </Tab>
            ))}
          </TabList>
        </TabsRoot>
        <Button compact onClick={handleResetAll}>
          {t("settings.shortcuts.restoreDefault")}
        </Button>
      </div>

      {sectionsToRender.map((sectionId) => {
        const meta = OTTER_SHORTCUT_CATEGORIES.find((cat) => cat.id === sectionId);
        const items = OTTER_UNIFIED_SHORTCUTS.filter((item) => item.category === sectionId);
        const artBindings =
          sectionId === "art"
            ? draft.quick_bindings.filter((binding) => availableArtToolById.has(binding.art))
            : [];
        const totalCells = items.length + artBindings.length;
        const padEmptyCell = totalCells % 2 === 1;

        return (
          <section className="otter-shortcut-domain" key={sectionId}>
            {activeCat === "all" && meta?.sectionTitleKey ? (
              <header className="otter-shortcut-domain__header">
                <span>{t(meta.sectionTitleKey)}</span>
                {sectionId === "art" ? (
                  <Button
                    compact
                    disabled={!availableArtTools.length}
                    onClick={() => openQuickBindingEditor()}
                  >
                    {t("settings.shortcuts.bindArtShort")}
                  </Button>
                ) : null}
              </header>
            ) : sectionId === "art" ? (
              <header className="otter-shortcut-domain__header">
                <span>{t("settings.shortcuts.section.art")}</span>
                <Button
                  compact
                  disabled={!availableArtTools.length}
                  onClick={() => openQuickBindingEditor()}
                >
                  {t("settings.shortcuts.bindArtShort")}
                </Button>
              </header>
            ) : null}

            <div className="otter-shortcut-grid">
              {items.map(renderStandardCell)}
              {artBindings.map((binding) => {
                const tool = availableArtToolById.get(binding.art)!;
                const toolLabel = tool.name || tool.id;
                return (
                  <div className="otter-shortcut-cell otter-shortcut-cell--art" key={binding.id}>
                    <span className="otter-shortcut-cell__label">{toolLabel}</span>
                    <span className="otter-quick-binding-actions">
                      <Button
                        compact
                        variant="quiet"
                        className="otter-shortcut-row__keys"
                        aria-label={tf("settings.shortcuts.editShortcutAria", { label: toolLabel })}
                        onClick={() => openQuickBindingEditor(binding)}
                      >
                        <ShortcutKeySequence shortcuts={splitShortcutAlternatives(binding.key)} />
                      </Button>
                      <IconButton
                        compact
                        variant="quiet"
                        label={tf("settings.shortcuts.deleteShortcutAria", { label: toolLabel })}
                        onClick={() =>
                          setDraft((current) => ({
                            ...current,
                            quick_bindings: current.quick_bindings.filter((item) => item.id !== binding.id),
                          }))
                        }
                      >
                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
                          <path d="M18 6 6 18M6 6l12 12" />
                        </svg>
                      </IconButton>
                    </span>
                  </div>
                );
              })}
              {padEmptyCell ? <div className="otter-shortcut-cell otter-shortcut-cell--empty" aria-hidden="true" /> : null}
            </div>
          </section>
        );
      })}
    </div>
  );
}
