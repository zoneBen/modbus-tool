import { describe, expect, it } from "vitest";
import {
  buildAiContext,
  buildAiInventory,
  normalizeAiConfig,
  profileSecretKey,
  type AiContextSources,
} from "./ai-context";
import { DEFAULT_AI_CONFIG } from "@/types/ai";

function sources(): AiContextSources {
  return {
    sshProfiles: [
      {
        id: "ssh-1",
        name: "展厅主机",
        host: "192.168.10.20",
        port: 22,
        username: "root",
        auth: "password",
        keyPath: "",
        code: "888888",
        savePassword: true,
      },
    ],
    sshSecrets: {
      passwords: { "ssh-1": "super-secret-password" },
      passphrases: {},
    },
    dbProfiles: [
      {
        id: "db-1",
        name: "业务库",
        engine: "mysql",
        host: "10.0.0.5",
        port: 3306,
        username: "ops",
        database: "production",
        filePath: "",
        create: false,
        tls: false,
        savePassword: true,
      },
    ],
    dbPasswords: { "db-1": "db-secret-password" },
    mqttBrokers: [{ id: "broker-1", name: "Mosquitto", host: "10.0.0.6", port: 1883 }],
    mqttStatuses: { "broker-1": "connected" },
    alerts: [],
    frames: [],
    activeSessionId: "session-1",
    automationServerUrl: "https://tasks.example.com",
    locale: "zh-CN",
  };
}

describe("buildAiContext", () => {
  it("maps named targets without exposing saved credentials", () => {
    const context = buildAiContext(sources());
    const serialized = JSON.stringify(context);
    expect(serialized).not.toContain("super-secret-password");
    expect(serialized).not.toContain("db-secret-password");
    expect(context.sshProfiles[0]).toMatchObject({
      id: "ssh-1",
      name: "展厅主机",
      host: "192.168.10.20",
      hasSavedPassword: true,
    });
    expect(context.dbProfiles[0]).toMatchObject({
      name: "业务库",
      hasSavedPassword: true,
    });
    expect(context.mqttBrokers[0].status).toBe("connected");
    expect(context.automationServerUrl).toBe("https://tasks.example.com");
  });

  it("treats empty automation server URL as null", () => {
    const input = sources();
    input.automationServerUrl = "   ";
    expect(buildAiContext(input).automationServerUrl).toBeNull();
  });

  it("keeps only the latest frames and recent alerts", () => {
    const input = sources();
    input.frames = Array.from({ length: 40 }, (_, index) => ({
      timestamp: index,
      sessionId: "session-1",
      direction: "tx",
      summary: `frame-${index}`,
      status: "ok",
    }));
    const context = buildAiContext(input);
    expect(context.recentFrames).toHaveLength(30);
    expect(context.recentFrames[0].summary).toBe("frame-10");
    expect(context.recentFrames.at(-1)?.summary).toBe("frame-39");
  });

  it("builds a sanitized SSH/DB inventory for backend sync", () => {
    const input = sources();
    const inventory = buildAiInventory(input);
    expect(inventory.sshProfiles).toHaveLength(1);
    expect(inventory.sshProfiles[0]).toMatchObject({
      id: "ssh-1",
      name: "展厅主机",
      code: "888888",
      hasSavedPassword: true,
    });
    expect(inventory.dbProfiles[0]).toMatchObject({ id: "db-1", name: "业务库" });
    const serialized = JSON.stringify(inventory);
    expect(serialized).not.toContain("super-secret-password");
    expect(serialized).not.toContain("db-secret-password");
  });
});

describe("normalizeAiConfig", () => {
  it("fills missing nested fields with safe defaults", () => {
    const normalized = normalizeAiConfig({
      enabled: true,
      provider: { baseUrl: "https://api.deepseek.com", model: "deepseek-chat" } as never,
      capabilities: { ssh: false } as never,
    });
    expect(normalized.enabled).toBe(true);
    expect(normalized.provider.protocol).toBe("openai");
    expect(normalized.provider.timeoutMs).toBe(DEFAULT_AI_CONFIG.provider.timeoutMs);
    expect(normalized.provider.maxTokens).toBeNull();
    expect(normalized.capabilities.ssh).toBe(false);
    expect(normalized.capabilities.workspace).toBe(true);
    expect(normalized.autonomy).toBe("confirm");
    expect(normalized.maxSteps).toBe(DEFAULT_AI_CONFIG.maxSteps);
    expect(normalized.skillsFromCwd).toBe(true);
    expect(normalized.skillsDir).toBe("");
    expect(normalized.autoCompact).toBe(true);
    expect(normalized.autoCompactChars).toBe(200000);
    expect(normalized.mcpHttpEnabled).toBe(false);
    expect(normalized.mcpHttpPort).toBe(8330);
  });

  it("keeps a valid HTTP MCP port and falls back on invalid values", () => {
    expect(normalizeAiConfig({ mcpHttpEnabled: true, mcpHttpPort: 9100 })).toMatchObject({
      mcpHttpEnabled: true,
      mcpHttpPort: 9100,
    });
    expect(normalizeAiConfig({ mcpHttpPort: 0 }).mcpHttpPort).toBe(8330);
    expect(normalizeAiConfig({ mcpHttpPort: 70000 }).mcpHttpPort).toBe(8330);
    expect(normalizeAiConfig({ mcpHttpPort: Number.NaN }).mcpHttpPort).toBe(8330);
  });

  it("keeps anthropic protocol when configured", () => {
    const normalized = normalizeAiConfig({
      provider: {
        protocol: "anthropic",
        baseUrl: "https://opencode.ai/inference/go",
        model: "deepseek-v4.1-flash",
        timeoutMs: 120000,
        maxTokens: null,
      },
    });
    expect(normalized.provider.protocol).toBe("anthropic");
  });

  it("keeps ollama protocol when configured", () => {
    const normalized = normalizeAiConfig({
      provider: {
        protocol: "ollama",
        baseUrl: "http://127.0.0.1:11434",
        model: "qwen3.5:4b",
        timeoutMs: 120000,
        maxTokens: null,
      },
    });
    expect(normalized.provider.protocol).toBe("ollama");
    expect(normalized.provider.model).toBe("qwen3.5:4b");
  });

  it("clamps maxSteps and validates autonomy", () => {
    const normalized = normalizeAiConfig({
      autonomy: "full",
      maxSteps: 999,
    });
    expect(normalized.autonomy).toBe("full");
    expect(normalized.maxSteps).toBe(100);
    expect(normalizeAiConfig({ autonomy: "weird" as never }).autonomy).toBe("confirm");
  });

  it("migrates a legacy single provider into the default profile", () => {
    const normalized = normalizeAiConfig({
      provider: {
        protocol: "anthropic",
        baseUrl: "https://opencode.ai/inference/go",
        model: "deepseek-v4.1-flash",
        timeoutMs: 300000,
        maxTokens: 16384,
      },
    });
    expect(normalized.profiles).toHaveLength(1);
    expect(normalized.activeProfileId).toBe("default");
    expect(normalized.profiles[0].provider.protocol).toBe("anthropic");
    expect(normalized.provider.model).toBe("deepseek-v4.1-flash");
  });

  it("keeps multiple profiles and mirrors the active one", () => {
    const normalized = normalizeAiConfig({
      profiles: [
        {
          id: "default",
          name: "DeepSeek",
          provider: {
            protocol: "openai",
            baseUrl: "https://api.deepseek.com",
            model: "deepseek-chat",
            timeoutMs: 120000,
            maxTokens: null,
          },
        },
        {
          id: "open code!",
          name: " OpenCode ",
          provider: {
            protocol: "anthropic",
            baseUrl: "https://opencode.ai/inference/go",
            model: "deepseek-v4.1-flash",
            timeoutMs: 300000,
            maxTokens: 16384,
          },
        },
      ],
      activeProfileId: "open-code-",
    });
    expect(normalized.profiles).toHaveLength(2);
    expect(normalized.profiles[1]).toMatchObject({ id: "open-code-", name: "OpenCode" });
    expect(normalized.activeProfileId).toBe("open-code-");
    expect(normalized.provider.model).toBe("deepseek-v4.1-flash");
    const fallback = normalizeAiConfig({
      profiles: normalized.profiles,
      activeProfileId: "missing",
    });
    expect(fallback.activeProfileId).toBe("default");
    expect(fallback.provider.model).toBe("deepseek-chat");
    const active = normalizeAiConfig({
      profiles: normalized.profiles,
      activeProfileId: "open-code-",
    });
    expect(active.provider.protocol).toBe("anthropic");
    expect(active.provider.maxTokens).toBe(16384);
  });

  it("derives per-profile secret keys with legacy default fallback", () => {
    expect(profileSecretKey("default")).toBe("ai.provider.apiKey");
    expect(profileSecretKey("opencode")).toBe("ai.provider.opencode.apiKey");
  });
});
