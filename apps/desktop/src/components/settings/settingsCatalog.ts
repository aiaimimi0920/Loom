// Static public settings catalog for titlebar search navigation; never indexes user secrets or drafts.
import { uiTextFor } from "../../i18n/index.ts";
import type { SettingsAppId, SettingsSectionId } from "./settingsModel";

export interface SettingsCatalogEntry {
  id: string;
  app: SettingsAppId;
  category: SettingsSectionId;
  titleKey: string;
  keywords: readonly string[];
  keywordKey?: string;
}

export const LOOM_SETTINGS_SECTIONS: readonly SettingsSectionId[] = [
  "general",
  "mcp",
  "art-store",
  "capabilities",
  "ai",
  "cache",
  "network",
  "about",
];

export const OTTER_SETTINGS_SECTIONS: readonly SettingsSectionId[] = [
  "general",
  "shortcuts",
  "interactions",
  "cache",
  "network",
  "about",
];

export function settingsSectionsForApp(app: SettingsAppId): readonly SettingsSectionId[] {
  return app === "loom" ? LOOM_SETTINGS_SECTIONS : OTTER_SETTINGS_SECTIONS;
}

export function settingsSectionLabelKey(section: SettingsSectionId): string {
  return section === "art-store" ? "settings.sections.artStore" : `settings.sections.${section}`;
}

export const SETTINGS_SEARCH_CATALOG: readonly SettingsCatalogEntry[] = [
  { id: "loom-language", app: "loom", category: "general", titleKey: "settings.general.languageTitle", keywords: ["language", "locale"] },
  { id: "loom-theme", app: "loom", category: "general", titleKey: "settings.general.themeTitle", keywords: ["theme", "dark", "light", "appearance"] },
  { id: "loom-tray", app: "loom", category: "general", titleKey: "settings.general.closeToTrayTitle", keywords: ["tray", "close", "minimize"] },
  { id: "loom-connection", app: "loom", category: "network", titleKey: "settings.connection.modeTitle", keywords: ["server", "remote", "local", "connection"] },
  { id: "mcp-timeout", app: "loom", category: "mcp", titleKey: "settings.mcp.timeoutTitle", keywords: ["mcp", "timeout"] },
  { id: "mcp-memory", app: "loom", category: "mcp", titleKey: "settings.mcp.memoryLimitTitle", keywords: ["mcp", "memory", "ram"] },
  { id: "mcp-share", app: "loom", category: "mcp", titleKey: "settings.mcpShare.header", keywords: ["mcp", "share", "token", "relay"] },
  { id: "art-auto-update", app: "loom", category: "art-store", titleKey: "settings.artStore.autoUpdateTitle", keywords: ["art", "update"] },
  { id: "art-official-only", app: "loom", category: "art-store", titleKey: "settings.artStore.officialOnlyTitle", keywords: ["art", "official", "store"] },
  { id: "art-trust-policy", app: "loom", category: "art-store", titleKey: "settings.artStore.trustPolicyTitle", keywords: ["art", "trust", "signature", "policy"] },
  { id: "loom-capabilities", app: "loom", category: "capabilities", titleKey: "settings.sections.capabilities", keywords: ["capability", "ocr", "plugin"] },
  { id: "loom-ai-models", app: "loom", category: "ai", titleKey: "settings.sections.ai", keywords: ["ai", "model", "gguf", "gateway", "ollama", "llama-server"] },
  { id: "loom-ai-images", app: "loom", category: "ai", titleKey: "settings.images.tab", keywords: ["image", "upload"], keywordKey: "settings.images.access" },
  { id: "loom-cache-policy", app: "loom", category: "cache", titleKey: "settings.cache.loomLocalLabel", keywords: ["cache", "retention", "clean"] },
  { id: "loom-proxy", app: "loom", category: "network", titleKey: "settings.network.proxyModeTitle", keywords: ["proxy", "network", "socks5", "http"] },
  { id: "loom-about", app: "loom", category: "about", titleKey: "settings.about.version", keywords: ["version", "update", "log", "about"] },
  { id: "otter-language", app: "hook", category: "general", titleKey: "settings.general.languageTitle", keywords: ["otter", "language", "device"] },
  { id: "otter-theme", app: "hook", category: "general", titleKey: "settings.general.themeTitle", keywords: ["otter", "theme", "appearance"] },
  { id: "otter-dnd", app: "hook", category: "general", titleKey: "settings.otterGeneral.fullscreenDndTitle", keywords: ["otter", "fullscreen", "dnd", "games"] },
  { id: "otter-watermark", app: "hook", category: "general", titleKey: "settings.watermark.title", keywords: ["watermark", "export", "template"] },
  { id: "otter-shortcuts", app: "hook", category: "shortcuts", titleKey: "settings.sections.shortcuts", keywords: ["otter", "shortcut", "hotkey", "capture"] },
  { id: "otter-pin-interaction", app: "hook", category: "interactions", titleKey: "settings.pinInteraction.action", keywords: ["pin", "sticker", "double-click", "gesture"] },
  { id: "otter-force-redaction", app: "hook", category: "interactions", titleKey: "settings.pinInteraction.forceRedaction", keywords: ["ai", "mcp"], keywordKey: "settings.pinInteraction.redactionSearch" },
  { id: "otter-cache", app: "hook", category: "cache", titleKey: "settings.cache.temporaryLabel", keywords: ["otter", "cache", "recycle", "temp"] },
  { id: "otter-proxy", app: "hook", category: "network", titleKey: "settings.network.proxyModeTitle", keywords: ["otter", "proxy", "network"] },
  { id: "otter-about", app: "hook", category: "about", titleKey: "settings.about.version", keywords: ["otter", "version", "log", "about"] },
];

export function matchesSettingsEntry(entry: SettingsCatalogEntry, query: string): boolean {
  const keys = [entry.titleKey, settingsSectionLabelKey(entry.category)];
  if (entry.keywordKey) keys.push(entry.keywordKey);
  const candidates = [
    entry.app === "loom" ? "loom" : "otter",
    ...keys.flatMap((key) => [uiTextFor("en", key).toLocaleLowerCase(), uiTextFor("zh-Hans", key).toLocaleLowerCase()]),
    ...entry.keywords,
  ];
  return candidates.some((candidate) => candidate.includes(query));
}
