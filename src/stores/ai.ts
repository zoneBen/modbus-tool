import { defineStore } from "pinia";
import { ref } from "vue";
import { buildAiContext, formatAiError, normalizeAiConfig } from "@/lib/ai-context";
import { ipc } from "@/lib/ipc";
import type {
  AiAuditRecord,
  AiChatRequest,
  AiCompactResult,
  AiConfig,
  AiConfigView,
  AiConversationSummary,
  AiDeltaEvent,
  AiDiagnosticRecord,
  AiDoneEvent,
  AiMessageDto,
  AiProviderConfig,
  AiReportDetail,
  AiReportSummary,
  AiToolCallEvent,
  AiToolResultEvent,
} from "@/types/ai";
import { DEFAULT_AI_CONFIG } from "@/types/ai";
import { useAlertsStore } from "./alerts";
import { useDatabaseStore } from "./database";
import { useFramesStore } from "./frames";
import { useMqttStore } from "./mqtt";
import { useSessionsStore } from "./sessions";
import { useSettingsStore } from "./settings";
import { useSshStore } from "./ssh";

export const AI_API_KEY_SECRET = "ai.provider.apiKey";

export interface LiveToolCall extends AiToolCallEvent {
  result?: AiToolResultEvent;
  decision?: "approved" | "denied";
}

export type AiRunStatus = "idle" | "running" | "completed" | "cancelled" | "error";

function cloneDefaultConfig(): AiConfig {
  return normalizeAiConfig(JSON.parse(JSON.stringify(DEFAULT_AI_CONFIG)) as AiConfig);
}

export const useAiStore = defineStore("ai", () => {
  const ssh = useSshStore();
  const database = useDatabaseStore();
  const mqtt = useMqttStore();
  const alerts = useAlertsStore();
  const frames = useFramesStore();
  const sessions = useSessionsStore();
  const settings = useSettingsStore();

  const config = ref<AiConfig>(cloneDefaultConfig());
  const apiKeyConfigured = ref(false);
  const configLoaded = ref(false);
  const configError = ref<string | null>(null);

  const conversations = ref<AiConversationSummary[]>([]);
  const activeConversationId = ref<string | null>(null);
  const messages = ref<AiMessageDto[]>([]);
  const loadingConversation = ref(false);
  const compacting = ref(false);

  const activeRunId = ref<string | null>(null);
  const streamingText = ref("");
  const liveToolCalls = ref<LiveToolCall[]>([]);
  const pendingApproval = ref<LiveToolCall | null>(null);
  const runStatus = ref<AiRunStatus>("idle");
  const runError = ref<string | null>(null);

  const reports = ref<AiReportSummary[]>([]);
  const reportQuery = ref("");
  const selectedReport = ref<AiReportDetail | null>(null);
  const reportsError = ref<string | null>(null);

  const audit = ref<AiAuditRecord[]>([]);
  const auditError = ref<string | null>(null);

  const diagnostics = ref<AiDiagnosticRecord[]>([]);
  const diagnosticsError = ref<string | null>(null);

  let initialized = false;

  function buildContext() {
    return buildAiContext({
      sshProfiles: ssh.profiles,
      sshSecrets: {
        passwords: { ...ssh.passwords },
        passphrases: { ...ssh.passphrases },
      },
      dbProfiles: database.profiles,
      dbPasswords: { ...database.passwords },
      mqttBrokers: mqtt.brokers,
      mqttStatuses: { ...mqtt.statuses },
      alerts: alerts.records,
      frames: frames.frames,
      activeSessionId: sessions.activeSessionId ?? null,
      automationServerUrl: settings.automationServerUrl,
      locale: settings.locale,
    });
  }

  function applyConfigView(view: AiConfigView): void {
    config.value = normalizeAiConfig(view.config);
    apiKeyConfigured.value = Boolean(view.apiKeyConfigured);
    configLoaded.value = true;
  }

  async function refreshConfig(): Promise<void> {
    try {
      applyConfigView(await ipc.aiConfigGet());
      configError.value = null;
    } catch (error: unknown) {
      configError.value = formatAiError(error);
    }
  }

  async function saveConfig(next: AiConfig): Promise<void> {
    const view = await ipc.aiConfigSave(normalizeAiConfig(next));
    applyConfigView(view);
  }

  async function saveApiKey(value: string): Promise<void> {
    const trimmed = value.trim();
    if (!trimmed) return;
    await ipc.secretSave(AI_API_KEY_SECRET, trimmed);
    apiKeyConfigured.value = true;
  }

  async function clearApiKey(): Promise<void> {
    await ipc.secretDelete(AI_API_KEY_SECRET);
    apiKeyConfigured.value = false;
  }

  async function testConnection(provider?: AiProviderConfig | null): Promise<string> {
    return ipc.aiTestConnection(provider ?? null);
  }

  function resetRunState(): void {
    streamingText.value = "";
    liveToolCalls.value = [];
    pendingApproval.value = null;
    runError.value = null;
  }

  async function refreshConversations(): Promise<void> {
    try {
      conversations.value = await ipc.aiConversationsList();
    } catch {
      // Conversations list is non-critical when the backend is unavailable.
    }
  }

  async function reloadConversation(conversationId: string): Promise<void> {
    loadingConversation.value = true;
    try {
      const detail = await ipc.aiConversationGet(conversationId);
      if (activeConversationId.value === conversationId) {
        messages.value = detail.messages;
      }
    } catch (error: unknown) {
      runError.value = formatAiError(error);
    } finally {
      loadingConversation.value = false;
    }
  }

  async function openConversation(conversationId: string): Promise<void> {
    activeConversationId.value = conversationId;
    resetRunState();
    runStatus.value = "idle";
    await reloadConversation(conversationId);
  }

  function newConversation(): void {
    activeConversationId.value = null;
    messages.value = [];
    runStatus.value = "idle";
    resetRunState();
  }

  async function compactActiveConversation(): Promise<AiCompactResult> {
    const conversationId = activeConversationId.value;
    if (!conversationId) throw new Error("当前没有可压缩的对话");
    compacting.value = true;
    try {
      const result = await ipc.aiConversationCompact(conversationId);
      if (activeConversationId.value === conversationId) {
        messages.value = result.conversation.messages;
      }
      return result;
    } finally {
      compacting.value = false;
    }
  }

  async function deleteConversation(conversationId: string): Promise<void> {
    await ipc.aiConversationDelete(conversationId);
    if (activeConversationId.value === conversationId) {
      newConversation();
    }
    await refreshConversations();
  }

  async function sendMessage(text: string): Promise<void> {
    const trimmed = text.trim();
    if (!trimmed || activeRunId.value) return;
    const previousMessages = messages.value;
    const optimistic: AiMessageDto = {
      id: `local-${Date.now()}`,
      conversationId: activeConversationId.value ?? "",
      role: "user",
      content: trimmed,
      createdAtMs: Date.now(),
    };
    messages.value = [...messages.value, optimistic];
    resetRunState();
    runStatus.value = "running";
    const request: AiChatRequest = {
      conversationId: activeConversationId.value,
      message: trimmed,
      context: buildContext(),
    };
    try {
      const start = await ipc.aiChatSend(request);
      activeRunId.value = start.runId;
      activeConversationId.value = start.conversationId;
      void refreshConversations();
    } catch (error: unknown) {
      messages.value = previousMessages;
      activeRunId.value = null;
      runStatus.value = "error";
      runError.value = formatAiError(error);
      throw error;
    }
  }

  async function stopRun(): Promise<void> {
    const runId = activeRunId.value;
    if (!runId) return;
    try {
      await ipc.aiChatStop(runId);
    } catch (error: unknown) {
      runError.value = formatAiError(error);
    }
  }

  async function respondApproval(approved: boolean): Promise<void> {
    const pending = pendingApproval.value;
    const runId = activeRunId.value;
    if (!pending || !runId) return;
    pendingApproval.value = null;
    liveToolCalls.value = liveToolCalls.value.map((call) =>
      call.callId === pending.callId
        ? { ...call, decision: approved ? "approved" : "denied" }
        : call,
    );
    try {
      await ipc.aiApprovalRespond(runId, pending.callId, approved);
    } catch (error: unknown) {
      runError.value = formatAiError(error);
    }
  }

  function applyDelta(event: AiDeltaEvent): void {
    if (event.runId !== activeRunId.value) return;
    streamingText.value += event.delta;
  }

  function applyToolCall(event: AiToolCallEvent): void {
    if (event.runId !== activeRunId.value) return;
    const existing = liveToolCalls.value.find((call) => call.callId === event.callId);
    const next: LiveToolCall = existing
      ? { ...existing, ...event, result: existing.result, decision: existing.decision }
      : { ...event };
    liveToolCalls.value = existing
      ? liveToolCalls.value.map((call) => (call.callId === event.callId ? next : call))
      : [...liveToolCalls.value, next];
    if (event.needsApproval) pendingApproval.value = next;
  }

  function applyToolResult(event: AiToolResultEvent): void {
    if (event.runId !== activeRunId.value) return;
    liveToolCalls.value = liveToolCalls.value.map((call) =>
      call.callId === event.callId ? { ...call, result: event } : call,
    );
    if (pendingApproval.value?.callId === event.callId) pendingApproval.value = null;
  }

  async function finishRun(event: AiDoneEvent): Promise<void> {
    if (event.runId !== activeRunId.value) return;
    const conversationId = event.conversationId;
    activeRunId.value = null;
    pendingApproval.value = null;
    streamingText.value = "";
    runStatus.value =
      event.status === "completed"
        ? "completed"
        : event.status === "cancelled"
          ? "cancelled"
          : "error";
    runError.value = event.error ?? null;
    liveToolCalls.value = [];
    if (activeConversationId.value === conversationId) {
      await reloadConversation(conversationId);
    }
    void refreshConversations();
    void refreshAudit();
    void refreshReports();
    void refreshDiagnostics();
  }

  async function refreshReports(query?: string): Promise<void> {
    if (query !== undefined) reportQuery.value = query;
    try {
      const trimmed = reportQuery.value.trim();
      reports.value = await ipc.aiReportsList(trimmed || undefined);
      reportsError.value = null;
    } catch (error: unknown) {
      reportsError.value = formatAiError(error);
    }
  }

  async function openReport(reportId: string): Promise<void> {
    try {
      selectedReport.value = await ipc.aiReportGet(reportId);
    } catch (error: unknown) {
      reportsError.value = formatAiError(error);
    }
  }

  async function deleteReport(reportId: string): Promise<void> {
    await ipc.aiReportDelete(reportId);
    if (selectedReport.value?.id === reportId) selectedReport.value = null;
    await refreshReports();
  }

  async function refreshAudit(): Promise<void> {
    try {
      audit.value = await ipc.aiAuditList(300);
      auditError.value = null;
    } catch (error: unknown) {
      auditError.value = formatAiError(error);
    }
  }

  async function refreshDiagnostics(): Promise<void> {
    try {
      diagnostics.value = await ipc.aiDiagnosticsList(100);
      diagnosticsError.value = null;
    } catch (error: unknown) {
      diagnosticsError.value = formatAiError(error);
    }
  }

  async function clearDiagnostics(): Promise<void> {
    await ipc.aiDiagnosticsClear();
    diagnostics.value = [];
  }

  async function init(): Promise<void> {
    if (initialized) return;
    initialized = true;
    await ipc.on("ai:delta", applyDelta);
    await ipc.on("ai:tool_call", applyToolCall);
    await ipc.on("ai:tool_result", applyToolResult);
    await ipc.on("ai:done", (event) => {
      void finishRun(event);
    });
    await Promise.all([
      refreshConfig(),
      refreshConversations(),
      refreshAudit(),
      refreshReports(),
      refreshDiagnostics(),
    ]);
  }

  return {
    config,
    apiKeyConfigured,
    configLoaded,
    configError,
    conversations,
    activeConversationId,
    messages,
    loadingConversation,
    compacting,
    activeRunId,
    streamingText,
    liveToolCalls,
    pendingApproval,
    runStatus,
    runError,
    reports,
    reportQuery,
    selectedReport,
    reportsError,
    audit,
    auditError,
    diagnostics,
    diagnosticsError,
    init,
    refreshConfig,
    saveConfig,
    saveApiKey,
    clearApiKey,
    testConnection,
    refreshConversations,
    openConversation,
    newConversation,
    deleteConversation,
    compactActiveConversation,
    sendMessage,
    stopRun,
    respondApproval,
    refreshReports,
    openReport,
    deleteReport,
    refreshAudit,
    refreshDiagnostics,
    clearDiagnostics,
    buildContext,
  };
});
