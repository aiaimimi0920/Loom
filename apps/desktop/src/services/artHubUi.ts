import { currentLanguage, uiText, uiTextFor } from "../i18n/index.ts";
import type { ArtStoreEntry, LoomFramework, LoomToolDefinition } from "./loomApi";

export type ArtWorkspaceId = "registry" | "store";

export interface ArtWorkspaceItem {
  id: ArtWorkspaceId;
  label: string;
}

export type ArtDisplayLocale = "zh-CN" | "en-US";

export interface ArtPublisherIdentity {
  id: string;
  name: string;
  icon: string | null;
  initials: string;
}

export interface ArtDisplayIdentity {
  locale: ArtDisplayLocale;
  publisher: ArtPublisherIdentity;
  englishName: string;
  globalId: string | null;
  localizedName: string;
  localizedDescription: string;
}

export const artWorkspaceItems: ArtWorkspaceItem[] = [
  {
    id: "registry",
    get label() {
      return uiText("art.workspace.registry");
    },
  },
  {
    id: "store",
    get label() {
      return uiText("art.workspace.store");
    },
  },
];

const officialFrameworkExecutionTypes = new Set(["process", "cloud_api", "mcp", "workflow"]);

// The daemon lists known store slots by bare ID; installed publisher-qualified
// identities are not keys in the configured store's <id>.zip namespace.
export function isCatalogFrameworkSlot(framework: LoomFramework): boolean {
  return !framework.installed && !framework.publisher
    && framework.qualifiedId === framework.id && officialFrameworkExecutionTypes.has(framework.id);
}

const officialFrameworkMessageIds: Readonly<Record<string, string>> = {
  cloud_api: "art.framework.official.cloudApi",
  mcp: "art.framework.official.mcp",
  process: "art.framework.official.process",
  workflow: "art.framework.official.workflow",
};

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function nonEmptyString(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function artPublisherInitials(value: string): string {
  const words = value.trim().split(/\s+/u).filter(Boolean);
  if (words.length > 1) {
    return words
      .slice(0, 2)
      .map((word) => Array.from(word)[0] ?? "")
      .join("")
      .toUpperCase();
  }
  return (Array.from(words[0] ?? "Art")[0] ?? "A").toUpperCase();
}

function localizedMetadataValue(
  localization: Record<string, unknown> | null,
  collectionName: "names" | "descriptions",
  fieldName: "name" | "description",
  locale: ArtDisplayLocale,
): string | null {
  if (!localization) return null;
  const directLocale = asRecord(localization[locale]) ?? asRecord(localization[locale.startsWith("zh") ? "zh" : "en"]);
  const directValue = nonEmptyString(directLocale?.[fieldName]);
  if (directValue) return directValue;

  const values = asRecord(localization[collectionName]);
  const exactValue =
    nonEmptyString(values?.[locale]) ?? nonEmptyString(values?.[locale.startsWith("zh") ? "zh" : "en"]);
  if (exactValue) return exactValue;

  const defaultLocale = nonEmptyString(localization.defaultLocale);
  return defaultLocale ? nonEmptyString(values?.[defaultLocale]) : null;
}

export function artDisplayLocale(language?: string | null): ArtDisplayLocale {
  const effective = language?.trim() || currentLanguage();
  return effective.toLowerCase().startsWith("zh") ? "zh-CN" : "en-US";
}

export function artPublisherIconSource(icon: string | null | undefined): string | null {
  const normalized = icon?.trim();
  if (!normalized) return null;
  return /^(?:https:\/\/|data:image\/(?:png|jpe?g|webp|gif);base64,)/iu.test(normalized) ? normalized : null;
}

export function artPackageIdentity(tool: LoomToolDefinition): string | null {
  const metadata = asRecord(tool.metadata);
  const artPackage = asRecord(metadata?.artPackage);
  return nonEmptyString(artPackage?.qualifiedId);
}

export function artDisplayIdentity(
  tool: LoomToolDefinition,
  globalId?: string | null,
  language?: string | null,
): ArtDisplayIdentity {
  const locale = artDisplayLocale(language);
  const metadata = asRecord(tool.metadata);
  const packageSecurity = asRecord(metadata?.packageSecurity);
  const publisher = asRecord(metadata?.publisher) ?? asRecord(packageSecurity?.publisher);
  const authoring = asRecord(metadata?.authoring);
  const art = asRecord(metadata?.art);
  const artPackage = asRecord(metadata?.artPackage);
  const localization = asRecord(metadata?.localization);
  const publisherId = nonEmptyString(publisher?.id) ?? nonEmptyString(authoring?.owner) ?? "local.user";
  const publisherName =
    nonEmptyString(publisher?.name) ??
    nonEmptyString(authoring?.owner) ??
    (locale === "zh-CN" ? uiTextFor("zh-Hans", "art.localUser") : uiTextFor("en", "art.localUser"));
  const publisherIcon = nonEmptyString(publisher?.icon) ?? nonEmptyString(metadata?.publisherIcon);
  const localizedName = localizedMetadataValue(localization, "names", "name", locale) ?? tool.name ?? tool.id;
  const localizedDescription =
    localizedMetadataValue(localization, "descriptions", "description", locale) ?? tool.description ?? "";
  const englishName = nonEmptyString(art?.englishName) ?? tool.id;
  const resolvedGlobalId =
    [
      nonEmptyString(art?.globalId),
      nonEmptyString(artPackage?.globalId),
      nonEmptyString(metadata?.globalId),
      nonEmptyString(globalId),
    ].find((candidate): candidate is string => Boolean(candidate && /^NA\d{11}$/u.test(candidate))) ?? null;

  return {
    locale,
    publisher: {
      id: publisherId,
      name: publisherName,
      icon: publisherIcon,
      initials: artPublisherInitials(
        publisherIcon && !artPublisherIconSource(publisherIcon) ? publisherIcon : publisherName,
      ),
    },
    englishName,
    globalId: resolvedGlobalId,
    localizedName,
    localizedDescription,
  };
}

export function frameworkIdentity(framework: LoomFramework): string {
  return framework.qualifiedId || framework.id;
}

export function toggleArtFrameworkFilter(
  current: ReadonlySet<string> | null,
  frameworkIds: readonly string[],
  frameworkId: string,
): Set<string> | null {
  const next = current === null ? new Set(frameworkIds) : new Set(current);
  if (next.has(frameworkId)) next.delete(frameworkId);
  else next.add(frameworkId);
  // A selected framework can temporarily disappear from the catalog; equal counts do not prove equal sets.
  return next.size === frameworkIds.length && frameworkIds.every((id) => next.has(id)) ? null : next;
}

export function officialFrameworkDisplayName(reference: string | null | undefined): string | null {
  const normalized = reference?.trim();
  if (!normalized) return null;
  const id = normalized.startsWith("neuro.official/")
    ? normalized.slice("neuro.official/".length)
    : normalized.includes("/")
      ? null
      : normalized;
  const messageId = id && Object.hasOwn(officialFrameworkMessageIds, id)
    ? officialFrameworkMessageIds[id] : undefined;
  return messageId ? uiText(messageId) : null;
}

export function frameworkFilterLabel(framework: LoomFramework): string {
  const officialName = officialFrameworkDisplayName(frameworkIdentity(framework));
  const fallbackName = framework.name
    .trim()
    .replace(/\s*(?:\u6846\u67b6|framework)\s*$/iu, "")
    .trim();
  return officialName ?? (fallbackName || framework.id);
}

export function artFrameworkReference(tool: LoomToolDefinition): string | null {
  const metadata = asRecord(tool.metadata);
  const dependencies = asRecord(metadata?.dependencies);
  const authoring = asRecord(metadata?.authoring);
  const metadataReference = nonEmptyString(dependencies?.framework) ?? nonEmptyString(authoring?.frameworkId);
  if (metadataReference) return metadataReference;

  const executionType = nonEmptyString(tool.execution?.type);
  if (executionType === "framework_art") {
    return nonEmptyString(tool.execution?.framework);
  }
  return executionType && officialFrameworkExecutionTypes.has(executionType) ? executionType : null;
}

// Display uses the first catalog match, but filtering must not guess a publisher.
export function indexFrameworksForDisplay(frameworks: readonly LoomFramework[]): ReadonlyMap<string, LoomFramework> {
  const byReference = new Map<string, LoomFramework>();
  for (const framework of frameworks) {
    const identity = frameworkIdentity(framework);
    if (!byReference.has(identity)) byReference.set(identity, framework);
    if (!byReference.has(framework.id)) byReference.set(framework.id, framework);
  }
  return byReference;
}

function selectedFrameworkReferences(frameworks: readonly LoomFramework[], selected: ReadonlySet<string>) {
  const counts = new Map<string, number>();
  for (const { id } of frameworks) counts.set(id, (counts.get(id) ?? 0) + 1);
  const references = new Set<string>();
  for (const framework of frameworks) {
    const identity = frameworkIdentity(framework);
    if (!selected.has(identity)) continue;
    references.add(identity);
    if (counts.get(framework.id) === 1) references.add(framework.id);
  }
  return references;
}

export function filterToolsByFrameworks(
  tools: LoomToolDefinition[],
  frameworks: LoomFramework[],
  selectedFrameworkIds: ReadonlySet<string> | null,
): LoomToolDefinition[] {
  if (selectedFrameworkIds === null) return tools;
  if (selectedFrameworkIds.size === 0) return [];

  const references = selectedFrameworkReferences(frameworks, selectedFrameworkIds);
  if (!references.size) return [];
  return tools.filter((tool) => {
    const reference = artFrameworkReference(tool);
    return reference !== null && references.has(reference);
  });
}

export function isLocallyAuthoredTool(tool: LoomToolDefinition): boolean {
  const metadata = asRecord(tool.metadata);
  const packageSecurity = asRecord(metadata?.packageSecurity);
  return asRecord(metadata?.authoring) !== null && asRecord(packageSecurity?.publisher) === null;
}

export function filterArtStoreEntries<T extends ArtStoreEntry>(
  entries: readonly T[],
  frameworks: LoomFramework[],
  selectedFrameworkIds: ReadonlySet<string> | null,
  searchText: string,
  officialOnly: boolean,
): T[] {
  const query = searchText.trim().toLocaleLowerCase();
  const references = selectedFrameworkIds === null ? null : selectedFrameworkReferences(frameworks, selectedFrameworkIds);
  if (references?.size === 0) return [];

  return entries.filter((entry) => {
    if (officialOnly && entry.official !== true) return false;
    if (references !== null) {
      const reference = nonEmptyString(entry.framework);
      if (!reference || !references.has(reference)) return false;
    }
    if (!query) return true;
    return [entry.id, entry.qualifiedId, entry.globalId, entry.name, entry.description, entry.framework].some((value) =>
      value?.toLocaleLowerCase().includes(query),
    );
  });
}
