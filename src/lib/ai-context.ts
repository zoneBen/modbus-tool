import type { AiCapabilities, AiCapabilityKey, AiConfig, AiUiContext } from "@/types/ai";
import { AI_CAPABILITY_KEYS, DEFAULT_AI_CONFIG } from "@/types/ai";

export function normalizeAiConfig(input: Partial<AiConfig> | null | undefined): AiConfig {
  const base = DEFAULT_AI_CONFIG;
  const provider = { ...base.provider, ...(input?.provider ?? {}) };
  const capabilities = {
    ...base.capabilities,
    ...(input?.capabilities ?? {}),
  } as Record<AiCapabilityKey, unknown>;
  const normalizedCapabilities = {} as Record<AiCapabilityKey, boolean>;
  for (const key of AI_CAPABILITY_KEYS) {
    normalizedCapabilities[key] = capabilities[key] !== false;
  }
  return {
    enabled: Boolean(input?.enabled ?? base.enabled),
    mcpEnabled: Boolean(input?.mcpEnabled ?? base.mcpEnabled),
    autonomy: input?.autonomy === "full" ? "full" : "confirm",
    provider: {
      protocol: provider.protocol === "anthropic" ? "anthropic" : "openai",
      baseUrl: typeof provider.baseUrl === "string" ? provider.baseUrl : base.provider.baseUrl,
      model: typeof provider.model === "string" ? provider.model : base.provider.model,
      timeoutMs:
        typeof provider.timeoutMs === "number" && Number.isFinite(provider.timeoutMs)
          ? provider.timeoutMs
          : base.provider.timeoutMs,
      maxTokens:
        typeof provider.maxTokens === "number" && provider.maxTokens > 0
          ? Math.round(provider.maxTokens)
          : null,
    },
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
 * Build the sanitized UI context sent to the AI backend. Only explicitly
 * listed metadata fields are copied; passwords / passphrases never leave the
 * frontend stores.
 */
export function buildAiContext(sources: AiContextSources): AiUiContext {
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
