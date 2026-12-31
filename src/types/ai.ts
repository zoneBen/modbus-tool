export type AutonomyMode = "confirm" | "full";

export type AiProtocol = "openai" | "anthropic" | "ollama";

export interface AiProviderConfig {
  protocol: AiProtocol;
  baseUrl: string;
  model: string;
  timeoutMs: number;
  maxTokens: number | null;
}

export interface AiOllamaModel {
  name: string;
  size: number;
  modifiedAt: string;
  parameterSize?: string | null;
  quantizationLevel?: string | null;
}

export interface AiCapabilities {
  workspace: boolean;
  scans: boolean;
  networkTools: boolean;
  ssh: boolean;
  database: boolean;
  mqtt: boolean;
  automation: boolean;
  fileserver: boolean;
  localFiles: boolean;
}

export interface AiProviderProfile {
  id: string;
  name: string;
  provider: AiProviderConfig;
}

export interface AiConfig {
  enabled: boolean;
  mcpEnabled: boolean;
  mcpHttpEnabled: boolean;
  mcpHttpPort: number;
  autonomy: AutonomyMode;
  provider: AiProviderConfig;
  profiles: AiProviderProfile[];
  activeProfileId: string;
  capabilities: AiCapabilities;
  maxSteps: number;
  skillsFromCwd: boolean;
  skillsDir: string;
  autoCompact: boolean;
  autoCompactChars: number;
}

export interface AiConfigView {
  config: AiConfig;
  apiKeyConfigured: boolean;
  apiKeysConfigured?: Record<string, boolean>;
}

export interface AiMcpHttpStatus {
  running: boolean;
  port: number | null;
  urls: string[];
  error: string | null;
}

export interface AiAttachment {
  name?: string;
  mediaType: string;
  dataBase64: string;
}

export interface AiSshProfileRef {
  id: string;
  name: string;
  host: string;
  port: number;
  username: string;
  auth: "password" | "key";
  keyPath: string;
  code: string;
  hasSavedPassword: boolean;
}

export interface AiDbProfileRef {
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
  hasSavedPassword: boolean;
}

export interface AiMqttBrokerRef {
  id: string;
  name: string;
  host: string;
  port: number;
  status: string;
}

export interface AiAlertRef {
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
}

export interface AiFrameRef {
  timestamp: number;
  sessionId: string;
  direction: string;
  summary: string;
  status: string;
  latencyMs: number | null;
}

export interface AiUiContext {
  sshProfiles: AiSshProfileRef[];
  dbProfiles: AiDbProfileRef[];
  mqttBrokers: AiMqttBrokerRef[];
  recentAlerts: AiAlertRef[];
  recentFrames: AiFrameRef[];
  activeSessionId: string | null;
  automationServerUrl: string | null;
  locale: string | null;
}

export interface AiInventory {
  sshProfiles: AiSshProfileRef[];
  dbProfiles: AiDbProfileRef[];
}

export interface AiChatRequest {
  conversationId: string | null;
  message: string;
  attachments?: AiAttachment[];
  context: AiUiContext;
}

export interface AiChatStart {
  runId: string;
  conversationId: string;
}

export interface AiToolCallRecord {
  id: string;
  name: string;
  arguments: string;
}

export interface AiMessageDto {
  id: string;
  conversationId: string;
  role: "user" | "assistant" | "tool" | string;
  content: string;
  toolCalls?: AiToolCallRecord[];
  toolCallId?: string | null;
  name?: string | null;
  attachments?: AiAttachment[];
  createdAtMs: number;
}

export interface AiConversationSummary {
  id: string;
  title: string;
  createdAtMs: number;
  updatedAtMs: number;
  messageCount: number;
}

export interface AiConversationDetail {
  id: string;
  title: string;
  createdAtMs: number;
  updatedAtMs: number;
  messages: AiMessageDto[];
}

export interface AiAuditRecord {
  id: number;
  runId: string;
  conversationId: string;
  callId: string;
  toolName: string;
  feature: string;
  risk: string;
  sensitive: boolean;
  arguments: unknown;
  result: string;
  status: string;
  approved: boolean | null;
  caller: string;
  elapsedMs: number;
  createdAtMs: number;
}

export interface AiCompactResult {
  compacted: boolean;
  compactedMessages: number;
  conversation: AiConversationDetail;
}

export interface AiDiagnosticRecord {
  id: number;
  runId: string;
  conversationId: string;
  kind: "empty_response" | "provider_error" | "timeout" | "max_steps" | "agent_error" | string;
  message: string;
  detail: unknown;
  createdAtMs: number;
}

export interface AiReportSummary {
  id: string;
  conversationId: string;
  title: string;
  problem: string;
  rootCause: string;
  summary: string;
  relatedAlertIds: string[];
  relatedHistoryIds: string[];
  createdAtMs: number;
}

export interface AiReportDetail extends AiReportSummary {
  content: string;
}

export interface AiDeltaEvent {
  runId: string;
  conversationId: string;
  delta: string;
}

export interface AiReasoningEvent {
  runId: string;
  conversationId: string;
  delta: string;
  step: number;
}

export interface AiToolCallEvent {
  runId: string;
  conversationId: string;
  callId: string;
  name: string;
  feature: string;
  risk: string;
  sensitive: boolean;
  arguments: unknown;
  summary: string;
  needsApproval: boolean;
  status: "awaiting_approval" | "running";
}

export interface AiToolResultEvent {
  runId: string;
  conversationId: string;
  callId: string;
  name: string;
  status: "ok" | "error" | "denied";
  output: string;
  elapsedMs: number;
  approved: boolean | null;
}

export interface AiDoneEvent {
  runId: string;
  conversationId: string;
  status: "completed" | "cancelled" | "error";
  error: string | null;
}

export const DEFAULT_AI_PROVIDER: AiProviderConfig = {
  protocol: "openai",
  baseUrl: "https://api.deepseek.com",
  model: "deepseek-chat",
  timeoutMs: 120_000,
  maxTokens: null,
};

export const DEFAULT_AI_CONFIG: AiConfig = {
  enabled: false,
  mcpEnabled: false,
  mcpHttpEnabled: false,
  mcpHttpPort: 8330,
  autonomy: "confirm",
  provider: { ...DEFAULT_AI_PROVIDER },
  profiles: [{ id: "default", name: "默认配置", provider: { ...DEFAULT_AI_PROVIDER } }],
  activeProfileId: "default",
  capabilities: {
    workspace: true,
    scans: true,
    networkTools: true,
    ssh: true,
    database: true,
    mqtt: true,
    automation: true,
    fileserver: true,
    localFiles: true,
  },
  maxSteps: 12,
  skillsFromCwd: true,
  skillsDir: "",
  autoCompact: true,
  autoCompactChars: 200_000,
};

export const AI_PROVIDER_PRESETS: ReadonlyArray<{
  id: string;
  label: string;
  protocol: AiProtocol;
  baseUrl: string;
  model: string;
}> = [
  {
    id: "deepseek",
    label: "DeepSeek",
    protocol: "openai",
    baseUrl: "https://api.deepseek.com",
    model: "deepseek-chat",
  },
  {
    id: "qwen",
    label: "通义千问 (DashScope)",
    protocol: "openai",
    baseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1",
    model: "qwen-plus",
  },
  {
    id: "moonshot",
    label: "Kimi (Moonshot)",
    protocol: "openai",
    baseUrl: "https://api.moonshot.cn/v1",
    model: "moonshot-v1-8k",
  },
  {
    id: "zhipu",
    label: "智谱 GLM",
    protocol: "openai",
    baseUrl: "https://open.bigmodel.cn/api/paas/v4",
    model: "glm-4-plus",
  },
  {
    id: "openai",
    label: "OpenAI",
    protocol: "openai",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4o-mini",
  },
  {
    id: "ollama",
    label: "Ollama (本地)",
    protocol: "ollama",
    baseUrl: "http://127.0.0.1:11434",
    model: "qwen2.5:7b",
  },
  {
    id: "opencode",
    label: "OpenCode (Anthropic 兼容)",
    protocol: "anthropic",
    baseUrl: "https://opencode.ai/inference/go",
    model: "deepseek-v4.1-flash",
  },
];

export type AiCapabilityKey = keyof AiCapabilities;

export const AI_CAPABILITY_KEYS: readonly AiCapabilityKey[] = [
  "workspace",
  "scans",
  "networkTools",
  "ssh",
  "database",
  "mqtt",
  "automation",
  "fileserver",
  "localFiles",
];
