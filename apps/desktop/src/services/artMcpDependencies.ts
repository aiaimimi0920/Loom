import type { LoomMcpServer, LoomToolDefinition } from "./loomApi";

export type ArtMcpDependencyStatus = "ready" | "credentials_required" | "disabled" | "missing";

export interface ArtMcpDependencyState {
  dependencyId: string;
  server: LoomMcpServer | null;
  status: ArtMcpDependencyStatus;
}

const recordValue = (value: unknown): Record<string, unknown> | null =>
  value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;

const stringValue = (value: unknown): string => typeof value === "string" ? value.trim() : "";

export function artMcpDependencyIds(tool: LoomToolDefinition): string[] {
  const metadata = recordValue(tool.metadata);
  const dependencies = recordValue(metadata?.dependencies);
  const servers = Array.isArray(dependencies?.mcpServers) ? dependencies.mcpServers : [];
  if (!servers.length) return [];
  return [...new Set(servers
    .map(recordValue)
    .map((dependency) => stringValue(dependency?.id))
    .filter(Boolean))];
}

export function indexArtMcpServers(servers: readonly LoomMcpServer[]): ReadonlyMap<string, LoomMcpServer> {
  const byReference = new Map<string, LoomMcpServer>();
  for (const server of servers) {
    // Preserve the first server in snapshot order, even across different kinds of aliases.
    for (const key of [server.id, server.serverId, server.package?.qualifiedId]) {
      if (key && !byReference.has(key)) byReference.set(key, server);
    }
  }
  return byReference;
}

export function resolveArtMcpDependencies(
  tool: LoomToolDefinition,
  servers: LoomMcpServer[] | ReadonlyMap<string, LoomMcpServer>,
): ArtMcpDependencyState[] {
  const ids = artMcpDependencyIds(tool);
  if (!ids.length) return [];
  const byReference = Array.isArray(servers) ? indexArtMcpServers(servers) : servers;
  return ids.map((dependencyId) => {
    const server = byReference.get(dependencyId) ?? null;
    if (!server) return { dependencyId, server, status: "missing" };
    if (server.enabled === false) return { dependencyId, server, status: "disabled" };
    if (server.credentialRequired && !server.credentialBound) {
      return { dependencyId, server, status: "credentials_required" };
    }
    return { dependencyId, server, status: "ready" };
  });
}
