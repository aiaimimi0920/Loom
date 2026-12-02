// Bridges native system-tray section navigation and language changes into the desktop React shell.
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect } from "react";
import type { SectionId } from "../components/app/appShell";
import { parsePersistedDisplayLanguage, setLanguage } from "../i18n/index.ts";
import { isDesktopTauriShell } from "../services/loomRuntimeTarget";
import { setNativeDisplayVisible } from "../services/displayPolling";

const TRAY_SECTIONS: ReadonlySet<SectionId> = new Set<SectionId>([
  "mcp",
  "registry",
  "otter-bridge",
  "devices",
  "settings",
]);

export const LOOM_TRAY_LANGUAGE_DOM_EVENT = "loom:tray-language";

export function useDesktopTrayEvents(onSelectSection: (section: SectionId) => void): void {
  useEffect(() => {
    if (!isDesktopTauriShell()) return;
    let disposed = false;
    const cleanups: Array<() => void> = [];
    let updated = false;
    void listen<boolean>("loom://window-visible", ({ payload }) => {
      if (disposed) return;
      updated = true;
      setNativeDisplayVisible(payload);
    }).then(async unlisten => {
      if (disposed) { unlisten(); return; }
      cleanups.push(unlisten);
      const visible = await getCurrentWindow().isVisible();
      if (!disposed && !updated) setNativeDisplayVisible(visible);
    }).catch(() => undefined); // DOM visibility still applies if the native query is unavailable.

    void listen<string>("loom://tray-navigate", (event) => {
      if (disposed) return;
      const target = event.payload as SectionId;
      if (TRAY_SECTIONS.has(target)) {
        onSelectSection(target);
      }
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else cleanups.push(unlisten);
      })
      .catch(() => undefined);

    void listen<string>("loom://tray-language", (event) => {
      if (disposed) return;
      const language = parsePersistedDisplayLanguage(event.payload);
      setLanguage(language);
      document.documentElement.lang = language;
      window.dispatchEvent(new CustomEvent<string>(LOOM_TRAY_LANGUAGE_DOM_EVENT, { detail: language }));
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else cleanups.push(unlisten);
      })
      .catch(() => undefined);

    return () => {
      disposed = true;
      for (const unlisten of cleanups) {
        unlisten();
      }
    };
  }, [onSelectSection]);
}
