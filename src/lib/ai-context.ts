import type {
  AiCapabilities,
  AiCapabilityKey,
  AiConfig,
  AiInventory,
  AiProviderConfig,
  AiProviderProfile,
  AiUiContext,
} from "@/types/ai";
import { AI_CAPABILITY_KEYS, DEFAULT_AI_CONFIG } from "@/types/ai";

export const AI_API_KEY_SECRET = "ai.provider.apiKey";
export const DEFAULT_AI_PROFILE_ID = "default";

export function profileSecretKey(profileId: string): string {
  return profileId === DEFAULT_AI_PROFILE_ID
    ? AI_API_KEY_SECRET
    : `ai.provider.${profileId}.apiKey`;
}

function normalizeProvider(input: Partial<AiProviderConfig> | null | undefined): AiProviderConfig {
  const base = DEFAULT_AI_CONFIG.provider;
  const provider = { ...base, ...(input ?? {}) };
  return {
    protocol:
      provider.protocol === "anthropic"
        ? "anthropic"
        : provider.protocol === "ollama"
          ? "ollama"
          : "openai",
    baseUrl: typeof provider.baseUrl === "string" ? provider.baseUrl : base.baseUrl,
    model: typeof provider.model === "string" ? provider.model : base.model,
    timeoutMs:
      typeof provider.timeoutMs === "number" && Number.isFinite(provider.timeoutMs)
        ? provider.timeoutMs
        : base.timeoutMs,
    maxTokens:
      typeof provider.maxTokens === "number" && provider.maxTokens > 0
        ? Math.round(provider.maxTokens)
        : null,
  };
}

function sanitizeProfileId(value: unknown, fallback: string): string {
  const cleaned =
    typeof value === "string"
      ? value
          .trim()
          .replace(/[^a-zA-Z0-9_-]/g, "-")
          .slice(0, 48)
      : "";
  return cleaned || fallback;
}

export function normalizeAiConfig(input: Partial<AiConfig> | null | undefined): AiConfig {
  const base = DEFAULT_AI_CONFIG;
  const capabilities = {
    ...base.capabilities,
    ...(input?.capabilities ?? {}),
  } as Record<AiCapabilityKey, unknown>;
  const normalizedCapabilities = {} as Record<AiCapabilityKey, boolean>;
  for (const key of AI_CAPABILITY_KEYS) {
    normalizedCapabilities[key] = capabilities[key] !== false;
  }
  const rawProfiles = Array.isArray(input?.profiles) ? input.profiles.slice(0, 20) : [];
  const profiles: AiProviderProfile[] = rawProfiles.length
    ? (() => {
        const used = new Set<string>();
        return rawProfiles.map((profile, index) => {
          const fallbackId = index === 0 ? DEFAULT_AI_PROFILE_ID : `profile-${index + 1}`;
          let id = sanitizeProfileId(profile?.id, fallbackId);
          if (used.has(id)) {
            const baseId = id;
            let suffix = 2;
            while (used.has(`${baseId}-${suffix}`)) suffix += 1;
            id = `${baseId}-${suffix}`;
          }
          used.add(id);
          const rawName = typeof profile?.name === "string" ? profile.name.trim() : "";
          return {
            id,
            name: rawName ? rawName.slice(0, 40) : `配置 ${index + 1}`,
            provider: normalizeProvider(profile?.provider),
          };
        });
      })()
    : [
        {
          id: sanitizeProfileId(input?.activeProfileId, DEFAULT_AI_PROFILE_ID),
          name: "默认配置",
          provider: normalizeProvider(input?.provider),
        },
      ];
  const requestedActive =
    typeof input?.activeProfileId === "string" ? input.activeProfileId.trim() : "";
  const activeProfileId = profiles.some((profile) => profile.id === requestedActive)
    ? requestedActive
    : profiles.some((profile) => profile.id === DEFAULT_AI_PROFILE_ID)
      ? DEFAULT_AI_PROFILE_ID
      : profiles[0].id;
  const activeProvider =
    profiles.find((profile) => profile.id === activeProfileId)?.provider ?? profiles[0].provider;
  const mcpHttpPort =
    typeof input?.mcpHttpPort === "number" &&
    Number.isFinite(input.mcpHttpPort) &&
    input.mcpHttpPort >= 1 &&
    input.mcpHttpPort <= 65535
      ? Math.round(input.mcpHttpPort)
      : base.mcpHttpPort;
  return {
    enabled: Boolean(input?.enabled ?? base.enabled),
    mcpEnabled: Boolean(input?.mcpEnabled ?? base.mcpEnabled),
    mcpHttpEnabled: Boolean(input?.mcpHttpEnabled ?? base.mcpHttpEnabled),
    mcpHttpPort,
    autonomy: input?.autonomy === "full" ? "full" : "confirm",
    provider: { ...activeProvider },
    profiles,
    activeProfileId,
    capabilities: normalizedCapabilities as AiCapabilities,
    maxSteps:
      typeof input?.maxSteps === "number" && Number.isFinite(input.maxSteps)
        ? Math.min(100, Math.max(1, Math.round(input.maxSteps)))
        : base.maxSteps,
    skillsFromCwd:
      typeof input?.skillsFromCwd === "boolean" ? input.skillsFromCwd : base.skillsFromCwd,
    skillsDir: typeof input?.skillsDir === "string" ? input.skillsDir : base.skillsDir,
    autoCompact: typeof input?.autoCompact === "boolean" ? input.autoCompact : base.autoCompact,
    autoCompactChars:
      typeof input?.autoCompactChars === "number" && Number.isFinite(input.autoCompactChars)
        ? Math.min(2_000_000, Math.max(10_000, Math.round(input.autoCompactChars)))
        : base.autoCompactChars,
  };
}

export interface AiContextSources {
  sshProfiles: Array<{
    id: string;
    name: string;
    host: string;
    port: number;
    username: string;
    auth: "password" | "key";
    keyPath: string;
    code: string;
    savePassword: boolean;
  }>;
  sshSecrets: {
    passwords: Record<string, string>;
    passphrases: Record<string, string>;
  };
  dbProfiles: Array<{
    id: string;
    name: string;
    engine: string;
    host: string;
    port: number;
    username: string;
    database: string;
    filePath: string;
    create: boolean;
    tls: boolean;
    savePassword: boolean;
  }>;
  dbPasswords: Record<string, string>;
  mqttBrokers: Array<{ id: string; name: string; host: string; port: number }>;
  mqttStatuses: Record<string, string>;
  alerts: Array<{
    timestamp: number;
    sessionId: string;
    definitionName: string;
    address: number;
    meaning: string;
    description: string;
    severity: string;
    value: number;
    threshold: number;
    triggered: boolean;
  }>;
  frames: Array<{
    timestamp: number;
    sessionId: string;
    direction: string;
    summary: string;
    status: string;
    latencyMs?: number;
  }>;
  activeSessionId: string | null;
  automationServerUrl: string;
  locale: string;
}

/**
 * Build the sanitized SSH/database profile inventory persisted to the backend
 * so AI tools can resolve terminals configured in the SSH console (including
 * external MCP clients that have no chat context attached).
 */
export function buildAiInventory(
  sources: Pick<AiContextSources, "sshProfiles" | "sshSecrets" | "dbProfiles" | "dbPasswords">,
): AiInventory {
  return {
    sshProfiles: sources.sshProfiles.map((profile) => {
      const isKey = profile.auth === "key";
      const hasSavedPassword = isKey
        ? profile.keyPath.trim().length > 0
        : Boolean(
            profile.savePassword &&
            (sources.sshSecrets.passwords[profile.id] ||
              sources.sshSecrets.passphrases[profile.id]),
          );
      return {
        id: profile.id,
        name: profile.name,
        host: profile.host,
        port: profile.port,
        username: profile.username,
        auth: isKey ? "key" : "password",
        keyPath: profile.keyPath,
        code: profile.code,
        hasSavedPassword,
      };
    }),
    dbProfiles: sources.dbProfiles.map((profile) => ({
      id: profile.id,
      name: profile.name,
      engine: profile.engine,
      host: profile.host,
      port: profile.port,
      username: profile.username,
      database: profile.database,
      filePath: profile.filePath,
      create: Boolean(profile.create),
      tls: Boolean(profile.tls),
      hasSavedPassword: Boolean(profile.savePassword && sources.dbPasswords[profile.id]),
    })),
  };
}

/**
 * Build the sanitized UI context sent to the AI backend. Only explicitly
 * listed metadata fields are copied; passwords / passphrases never leave the
 * frontend stores.
 */
export function buildAiContext(sources: AiContextSources): AiUiContext {
  const inventory = buildAiInventory(sources);
  return {
    sshProfiles: inventory.sshProfiles,
    dbProfiles: inventory.dbProfiles,
    mqttBrokers: sources.mqttBrokers.map((broker) => ({
      id: broker.id,
      name: broker.name,
      host: broker.host,
      port: broker.port,
      status: sources.mqttStatuses[broker.id] ?? "disconnected",
    })),
    recentAlerts: sources.alerts.slice(0, 30).map((alert) => ({
      timestamp: alert.timestamp,
      sessionId: alert.sessionId,
      definitionName: alert.definitionName,
      address: alert.address,
      meaning: alert.meaning,
      description: alert.description,
      severity: alert.severity,
      value: alert.value,
      threshold: alert.threshold,
      triggered: Boolean(alert.triggered),
    })),
    recentFrames: sources.frames.slice(-30).map((frame) => ({
      timestamp: frame.timestamp,
      sessionId: frame.sessionId,
      direction: frame.direction,
      summary: frame.summary,
      status: frame.status,
      latencyMs: frame.latencyMs ?? null,
    })),
    activeSessionId: sources.activeSessionId,
    automationServerUrl: sources.automationServerUrl.trim() || null,
    locale: sources.locale,
  };
}

export function formatAiError(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "object" && error !== null) {
    const candidate = error as { detail?: unknown; message?: unknown };
    if (typeof candidate.detail === "string" && candidate.detail) return candidate.detail;
    if (typeof candidate.message === "string" && candidate.message) return candidate.message;
  }
  return String(error);
}
