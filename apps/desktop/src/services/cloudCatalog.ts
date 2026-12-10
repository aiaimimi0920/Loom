import { postJson } from "./loomApi/transport.ts";
import type { ArtStoreEntry } from "./loomApi/arts.ts";
import type { CloudPackageSelection } from "./cloudPackageInstall.ts";
import type { McpMarketServer } from "./mcpMarketplace/types.ts";

export const TROVE_STORE_ORIGIN = "https://assetlibrary.aiaimimi.com";

export interface CloudLoomPackageMetadata {
  packageId: string;
  qualifiedId: string;
  name: string;
  version: string;
  description: string;
  publisherId: string;
  publisherName: string;
  framework: string | null;
  transport: string | null;
  tools: string[];
  signed: boolean;
}

export interface CloudPublication extends CloudPackageSelection {
  title: string;
  label: string;
  resourceId?: string;
  space?: string;
  summary?: string;
  detail?: string;
  official?: boolean;
  loomPackage?: CloudLoomPackageMetadata;
}

export interface CloudPublicationPage {
  items: CloudPublication[];
  nextAfter: string | null;
}

export interface CloudArtEntry extends ArtStoreEntry {
  publication: CloudPublication;
}

export interface CloudCatalogFilter {
  section?: "applications" | "loom" | "assets";
  space?: "general" | "loom" | "otter" | "framelab";
  kind?: "art" | "capability" | "mcp" | "application";
  q?: string;
  latest?: boolean;
}

function validLoomPackage(value: unknown): value is CloudLoomPackageMetadata {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const raw = value as Record<string, unknown>;
  return (
    typeof raw.packageId === "string" &&
    typeof raw.qualifiedId === "string" &&
    typeof raw.name === "string" &&
    typeof raw.version === "string" &&
    typeof raw.description === "string" &&
    typeof raw.publisherId === "string" &&
    typeof raw.publisherName === "string" &&
    (raw.framework === null || typeof raw.framework === "string") &&
    (raw.transport === null || typeof raw.transport === "string") &&
    Array.isArray(raw.tools) &&
    typeof raw.signed === "boolean"
  );
}

export function parseCloudPublicationPage(value: unknown): CloudPublicationPage {
  const page = value as Partial<CloudPublicationPage> | null;
  if (
    !page ||
    !Array.isArray(page.items) ||
    page.items.length > 100 ||
    (page.nextAfter !== null &&
      (typeof page.nextAfter !== "string" || !page.nextAfter || page.nextAfter.length > 512))
  )
    throw new Error("asset_library_response_invalid");
  for (const item of page.items) {
    const limit =
      item?.kind === "application" && item.policy === "application-large-zip-format-v1"
        ? 96_000_000
        : 8 * 1024 * 1024;
    if (
      !item ||
      typeof item.id !== "string" ||
      !item.id ||
      typeof item.title !== "string" ||
      typeof item.label !== "string" ||
      !["art", "capability", "mcp", "application"].includes(item.kind) ||
      !Number.isSafeInteger(item.size) ||
      item.size <= 0 ||
      item.size > limit ||
      typeof item.sha256 !== "string" ||
      !/^[0-9a-f]{64}$/.test(item.sha256) ||
      (item.policy !== undefined && typeof item.policy !== "string") ||
      (item.official !== undefined && typeof item.official !== "boolean") ||
      (item.loomPackage !== undefined && !validLoomPackage(item.loomPackage))
    )
      throw new Error("asset_library_response_invalid");
  }
  return page as CloudPublicationPage;
}

export async function fetchCloudArtCatalog(
  baseUrl: string,
  after = "",
  filter?: CloudCatalogFilter,
) {
  const payload = filter
    ? {
        after,
        ...(filter.section ? { section: filter.section } : {}),
        ...(filter.space ? { space: filter.space } : {}),
        ...(filter.kind ? { kind: filter.kind } : {}),
        ...(filter.q?.trim() ? { q: filter.q.trim() } : {}),
        ...(filter.latest ? { latest: true } : {}),
      }
    : { after };
  const page = parseCloudPublicationPage(
    await postJson<unknown>(baseUrl, "/v1/asset-library/catalog", payload),
  );
  const arts: CloudArtEntry[] = page.items
    .filter((item) => item.kind === "art")
    .map((publication) => {
      const meta = publication.loomPackage;
      const description = publication.summary || meta?.description || "";
      // Package metadata is self-declared; the store must approve this exact release.
      const official =
        publication.official === true &&
        meta?.publisherId === "neuro.official" &&
        meta.signed &&
        meta.qualifiedId === `neuro.official/${meta.packageId}`;
      return {
        id: meta?.packageId || publication.id,
        ...(meta?.qualifiedId ? { qualifiedId: meta.qualifiedId } : {}),
        ...(publication.resourceId ? { globalId: `trove:${publication.resourceId}` } : {}),
        name: publication.title || meta?.name || publication.id,
        ...(description ? { description } : {}),
        ...(meta?.framework ? { framework: meta.framework } : {}),
        latestVersion: meta?.version || publication.label,
        ...(official ? { official } : {}),
        publication,
      };
    });
  return { arts, nextAfter: page.nextAfter };
}

export function mapCloudPublicationToMcpMarketServer(
  publication: CloudPublication,
): McpMarketServer {
  const meta = publication.loomPackage;
  const id = meta?.qualifiedId || meta?.packageId || publication.id;
  const transport = meta?.transport === "streamable-http" ? "streamable-http" : "stdio";
  const version = meta?.version || publication.label;
  const description =
    publication.summary ||
    meta?.description ||
    (meta?.tools.length ? `Tools: ${meta.tools.join(", ")}` : `v${version}`);
  const installSource = {
    registry: "remote" as const,
    packageName: id,
    version,
  };
  return {
    id,
    name: publication.title || meta?.name || id,
    description,
    category: transport === "streamable-http" ? "Web" : "Utility",
    transport,
    command: "",
    args: [],
    env: {},
    url: "",
    headers: {},
    sourceUrl: `${TROVE_STORE_ORIGIN}/#loom?kind=mcp`,
    sourceLabel: "Trove",
    sourceKind: "trove",
    cloudPublication: publication,
    installSource,
    author: meta?.publisherName || meta?.publisherId || undefined,
    defaultEnabled: true,
    installOptions: [
      {
        id: `trove:${publication.id}`,
        label: "Trove Package",
        transport,
        command: "",
        args: [],
        env: {},
        url: "",
        headers: {},
        installSource,
      },
    ],
  };
}

export async function fetchCloudMcpCatalog(baseUrl: string, after = "") {
  const page = parseCloudPublicationPage(
    await postJson<unknown>(baseUrl, "/v1/asset-library/catalog", {
      after,
      section: "loom",
      kind: "mcp",
      latest: true,
    }),
  );
  const servers = page.items
    .filter((item) => item.kind === "mcp")
    .map(mapCloudPublicationToMcpMarketServer);
  return { servers, nextAfter: page.nextAfter };
}
