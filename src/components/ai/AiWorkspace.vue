<script setup lang="ts">
import {
  Archive,
  Bot,
  Bug,
  Copy,
  FileText,
  Loader2,
  MessageSquare,
  Minimize2,
  Plus,
  ScrollText,
  Send,
  Settings2,
  Sparkles,
  Square,
  Trash2,
} from "@lucide/vue";
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import ApprovalDialog from "./ApprovalDialog.vue";
import AiAuditPanel from "./AiAuditPanel.vue";
import AiDiagnosticsPanel from "./AiDiagnosticsPanel.vue";
import AiReportsPanel from "./AiReportsPanel.vue";
import ToolCallCard from "./ToolCallCard.vue";
import MarkdownView from "@/components/common/MarkdownView.vue";
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { formatAiError } from "@/lib/ai-context";
import { copyText } from "@/lib/clipboard";
import { useAiStore, type LiveToolCall } from "@/stores/ai";
import { useSessionsStore } from "@/stores/sessions";
import type { AiMessageDto, AiConversationSummary } from "@/types/ai";

const emit = defineEmits<{
  (event: "open-settings"): void;
  (event: "open-automation-history", historyId: string): void;
}>();

const { t } = useI18n();
const ai = useAiStore();
const sessions = useSessionsStore();

type WorkspaceTab = "chat" | "reports" | "audit" | "diagnostics";
type CardStatus = "running" | "ok" | "error" | "denied" | "awaiting_approval";

const activeTab = ref<WorkspaceTab>("chat");
const inputText = ref("");
const scrollEl = ref<HTMLElement | null>(null);
const deleteTarget = ref<AiConversationSummary | null>(null);

const tabs = computed<Array<{ id: WorkspaceTab; label: string; icon: typeof MessageSquare }>>(
  () => [
    { id: "chat", label: t("ai.tabs.chat"), icon: MessageSquare },
    { id: "reports", label: t("ai.tabs.reports"), icon: FileText },
    { id: "audit", label: t("ai.tabs.audit"), icon: ScrollText },
    { id: "diagnostics", label: t("ai.tabs.diagnostics"), icon: Bug },
  ],
);

const modelLabel = computed(() => ai.config.provider.model.trim() || t("ai.modelUnknown"));

const fullAutonomy = computed(() => ai.config.autonomy === "full");

const aiDisabled = computed(() => ai.configLoaded && !ai.config.enabled);

const canSend = computed(
  () => Boolean(inputText.value.trim()) && !ai.activeRunId && ai.config.enabled,
);

function scrollToBottom(): void {
  void nextTick(() => {
    const element = scrollEl.value;
    if (element) element.scrollTop = element.scrollHeight;
  });
}

watch(
  () => [ai.messages.length, ai.streamingText, ai.liveToolCalls.length, ai.runStatus],
  () => scrollToBottom(),
);

watch(activeTab, (tab) => {
  if (tab === "reports") void ai.refreshReports();
  if (tab === "audit") void ai.refreshAudit();
  if (tab === "diagnostics") void ai.refreshDiagnostics();
});

function formatDate(timestampMs: number): string {
  return new Date(timestampMs).toLocaleDateString();
}

function toolMessageStatus(content: string): CardStatus {
  try {
    const parsed = JSON.parse(content) as { error?: unknown; denied?: unknown };
    if (parsed && typeof parsed === "object") {
      if (parsed.denied) return "denied";
      if (parsed.error) return "error";
    }
  } catch {
    // plain text output counts as success
  }
  return "ok";
}

function liveStatus(call: LiveToolCall): CardStatus {
  if (call.decision === "denied") return "denied";
  if (call.result) return call.result.status;
  if (call.status === "awaiting_approval") return "awaiting_approval";
  return "running";
}

function isVisibleMessage(message: AiMessageDto): boolean {
  if (message.role === "assistant") return message.content.trim().length > 0;
  return true;
}

async function send(): Promise<void> {
  if (!canSend.value) return;
  const text = inputText.value;
  inputText.value = "";
  try {
    await ai.sendMessage(text);
  } catch (error: unknown) {
    inputText.value = text;
    toast.error(t("ai.sendFailed"), { description: formatAiError(error) });
  }
}

async function compactContext(): Promise<void> {
  if (ai.activeRunId || ai.compacting) return;
  try {
    const result = await ai.compactActiveConversation();
    if (result.compacted) {
      toast.success(t("ai.compactSuccess", { count: result.compactedMessages }));
    } else {
      toast.info(t("ai.compactTooShort"));
    }
  } catch (error: unknown) {
    toast.error(t("ai.compactFailed"), { description: formatAiError(error) });
  }
}

async function openDiagnostics(): Promise<void> {
  activeTab.value = "diagnostics";
  await ai.refreshDiagnostics();
}

async function copyRunError(): Promise<void> {
  const ok = await copyText(ai.runError ?? "");
  if (ok) toast.success(t("ai.copied"));
  else toast.error(t("ai.copyFailed"));
}

function stop(): void {
  void ai.stopRun();
}

function onApproval(approved: boolean): void {
  void ai.respondApproval(approved);
}

function openConversation(conversationId: string): void {
  void ai.openConversation(conversationId);
}

async function confirmDeleteConversation(): Promise<void> {
  const target = deleteTarget.value;
  deleteTarget.value = null;
  if (!target) return;
  try {
    await ai.deleteConversation(target.id);
  } catch (error: unknown) {
    toast.error(t("ai.loadConversationsFailed"), { description: formatAiError(error) });
  }
}

function handleKeydown(event: KeyboardEvent): void {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    void send();
  }
}

onMounted(() => {
  void ai.init();
});
</script>

<template>
  <div class="flex min-h-0 min-w-0 flex-1 flex-col bg-background">
    <header class="flex h-[56px] shrink-0 items-center gap-3 border-b border-hairline px-4">
      <div class="min-w-0">
        <h1 class="flex items-center gap-2 text-[14px] font-semibold tracking-tight">
          <Sparkles class="size-4 text-signal" />
          {{ t("ai.title") }}
        </h1>
        <p class="truncate text-[11px] text-muted-foreground">{{ t("ai.subtitle") }}</p>
      </div>
      <div class="ml-auto flex min-w-0 items-center gap-2">
        <span
          v-if="sessions.demo"
          class="hidden max-w-[240px] truncate rounded-full border border-sim/25 bg-sim/10 px-2 py-0.5 text-[10px] text-sim lg:inline-block"
          :title="t('ai.demoHint')"
        >
          {{ t("ai.demoHint") }}
        </span>
        <span
          class="hidden max-w-[220px] truncate rounded-full border border-hairline bg-well px-2 py-0.5 font-mono text-[10.5px] text-muted-foreground md:inline-block"
          :title="modelLabel"
        >
          {{ modelLabel }}
        </span>
        <span
          class="hidden shrink-0 rounded-full border px-2 py-0.5 text-[10px] sm:inline-block"
          :class="
            fullAutonomy
              ? 'border-warn/35 bg-warn/10 text-warn'
              : 'border-signal/25 bg-signal/10 text-signal'
          "
        >
          {{ fullAutonomy ? t("ai.autonomyFullBadge") : t("ai.autonomyConfirmBadge") }}
        </span>
        <div class="flex shrink-0 rounded-lg border border-hairline-strong bg-well p-0.5">
          <button
            v-for="tab in tabs"
            :key="tab.id"
            type="button"
            class="flex items-center gap-1.5 rounded-md px-2.5 py-1 text-[11px] transition-colors"
            :class="
              activeTab === tab.id
                ? 'bg-overlay-3 text-foreground'
                : 'text-muted-foreground hover:text-foreground'
            "
            :aria-pressed="activeTab === tab.id"
            @click="activeTab = tab.id"
          >
            <component :is="tab.icon" class="size-3.5" />
            {{ tab.label }}
          </button>
        </div>
      </div>
    </header>

    <template v-if="activeTab === 'chat'">
      <div class="flex min-h-0 flex-1">
        <aside class="flex w-[232px] shrink-0 flex-col border-r border-hairline bg-overlay-1">
          <div class="border-b border-hairline p-2.5">
            <Button
              variant="outline"
              size="sm"
              class="h-8 w-full justify-center gap-1.5 text-[11.5px]"
              @click="ai.newConversation()"
            >
              <Plus class="size-3.5" />
              {{ t("ai.newChat") }}
            </Button>
          </div>
          <div class="scrollbar-thin min-h-0 flex-1 overflow-y-auto p-2">
            <p
              v-if="!ai.conversations.length"
              class="px-2 py-5 text-center text-[11px] text-muted-foreground"
            >
              {{ t("ai.emptyConversations") }}
            </p>
            <div v-else class="space-y-0.5">
              <div
                v-for="conversation in ai.conversations"
                :key="conversation.id"
                class="group relative rounded-lg border transition-colors"
                :class="
                  ai.activeConversationId === conversation.id
                    ? 'border-signal/35 bg-signal/10'
                    : 'border-transparent hover:bg-overlay-2'
                "
              >
                <button
                  type="button"
                  class="w-full px-2.5 py-2 pr-7 text-left"
                  @click="openConversation(conversation.id)"
                >
                  <p class="truncate text-[11.5px] font-medium text-foreground">
                    {{ conversation.title || t("ai.newChat") }}
                  </p>
                  <p class="numeric mt-0.5 text-[10px] text-muted-foreground">
                    {{ conversation.messageCount }} · {{ formatDate(conversation.updatedAtMs) }}
                  </p>
                </button>
                <button
                  type="button"
                  class="absolute right-1.5 top-1.5 rounded p-1 text-muted-foreground opacity-0 transition-opacity hover:bg-overlay-3 hover:text-error group-hover:opacity-100"
                  :title="t('ai.deleteConversation')"
                  :aria-label="t('ai.deleteConversation')"
                  @click.stop="deleteTarget = conversation"
                >
                  <Trash2 class="size-3" />
                </button>
              </div>
            </div>
          </div>
        </aside>

        <main class="flex min-h-0 min-w-0 flex-1 flex-col">
          <div v-if="aiDisabled" class="flex min-h-0 flex-1 items-center justify-center p-8">
            <div class="max-w-[420px] text-center">
              <div
                class="mx-auto mb-3 flex size-12 items-center justify-center rounded-2xl border border-hairline bg-overlay-2"
              >
                <Bot class="size-5 text-muted-foreground" />
              </div>
              <h2 class="text-[13.5px] font-semibold">{{ t("ai.disabledTitle") }}</h2>
              <p class="mt-1.5 text-[11.5px] leading-relaxed text-muted-foreground">
                {{ t("ai.disabledHint") }}
              </p>
              <Button class="mt-4 gap-1.5 text-[12px]" size="sm" @click="emit('open-settings')">
                <Settings2 class="size-3.5" />
                {{ t("ai.openSettings") }}
              </Button>
            </div>
          </div>

          <template v-else>
            <div ref="scrollEl" class="scrollbar-thin min-h-0 flex-1 overflow-y-auto">
              <div class="mx-auto w-full max-w-[860px] space-y-3 px-5 py-4">
                <div
                  v-if="!ai.messages.length && ai.runStatus !== 'running'"
                  class="flex flex-col items-center justify-center py-16 text-center"
                >
                  <div
                    class="mb-3 flex size-12 items-center justify-center rounded-2xl border border-hairline bg-overlay-2"
                  >
                    <Sparkles class="size-5 text-signal" />
                  </div>
                  <h2 class="text-[13.5px] font-semibold">{{ t("ai.emptyChatTitle") }}</h2>
                  <p
                    class="mt-1.5 max-w-[460px] text-[11.5px] leading-relaxed text-muted-foreground"
                  >
                    {{ t("ai.emptyChatHint") }}
                  </p>
                </div>

                <template v-for="message in ai.messages" :key="message.id">
                  <div v-if="isVisibleMessage(message)" class="flex">
                    <div
                      v-if="message.role === 'summary'"
                      class="w-full max-w-[94%] rounded-xl border border-signal/25 bg-signal/5 px-3.5 py-2.5"
                    >
                      <p
                        class="mb-1.5 flex items-center gap-1.5 text-[10.5px] font-medium uppercase tracking-wide text-signal"
                      >
                        <Archive class="size-3" />
                        {{ t("ai.summaryLabel") }}
                      </p>
                      <MarkdownView :source="message.content" />
                    </div>
                    <div
                      v-else-if="message.role === 'user'"
                      class="ml-auto max-w-[86%] whitespace-pre-wrap break-words rounded-2xl rounded-br-md border border-signal/20 bg-signal/10 px-3.5 py-2 text-[12.5px] leading-relaxed text-foreground"
                    >
                      {{ message.content }}
                    </div>
                    <div
                      v-else-if="message.role === 'assistant'"
                      class="min-w-0 max-w-[92%] rounded-2xl rounded-bl-md border border-hairline bg-overlay-2 px-4 py-2.5 text-foreground"
                    >
                      <MarkdownView :source="message.content" />
                    </div>
                    <ToolCallCard
                      v-else-if="message.role === 'tool'"
                      class="w-full max-w-[92%]"
                      :name="message.name || 'tool'"
                      :status="toolMessageStatus(message.content)"
                      :output="message.content"
                    />
                  </div>
                </template>

                <template v-if="ai.activeRunId">
                  <ToolCallCard
                    v-for="call in ai.liveToolCalls"
                    :key="call.callId"
                    class="w-full max-w-[92%]"
                    :name="call.name"
                    :status="liveStatus(call)"
                    :feature="call.feature"
                    :risk="call.risk"
                    :sensitive="call.sensitive"
                    :arguments="call.arguments"
                    :output="call.result?.output ?? ''"
                    :elapsed-ms="call.result?.elapsedMs ?? null"
                    :approved="call.result?.approved ?? null"
                  />
                  <div v-if="ai.streamingText" class="flex">
                    <div
                      class="min-w-0 max-w-[92%] rounded-2xl rounded-bl-md border border-hairline bg-overlay-2 px-4 py-2.5 text-foreground"
                    >
                      <MarkdownView :source="ai.streamingText" />
                    </div>
                  </div>
                  <div
                    v-else-if="!ai.liveToolCalls.length"
                    class="flex items-center gap-2 text-[11.5px] text-muted-foreground"
                  >
                    <Loader2 class="size-3.5 animate-spin" />
                    {{ t("ai.thinking") }}
                  </div>
                </template>

                <p
                  v-if="ai.runStatus === 'cancelled'"
                  class="text-center text-[11px] text-muted-foreground"
                >
                  {{ t("ai.runCancelled") }}
                </p>
                <div
                  v-if="ai.runStatus === 'error'"
                  class="rounded-xl border border-error/30 bg-error/10 px-3.5 py-2.5 text-[11.5px] leading-relaxed text-error"
                >
                  <div class="flex flex-wrap items-start justify-between gap-2">
                    <div class="min-w-0 flex-1 whitespace-pre-wrap break-words">
                      <span class="font-medium">{{ t("ai.runError") }}：</span>
                      {{ ai.runError || t("ai.sendFailed") }}
                    </div>
                    <div class="flex shrink-0 items-center gap-1.5">
                      <Button
                        variant="outline"
                        size="sm"
                        class="h-7 gap-1 border-error/30 bg-transparent px-2 text-[10.5px] text-error hover:bg-error/10"
                        @click="copyRunError"
                      >
                        <Copy class="size-3" />
                        {{ t("ai.copyError") }}
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        class="h-7 gap-1 border-error/30 bg-transparent px-2 text-[10.5px] text-error hover:bg-error/10"
                        @click="openDiagnostics"
                      >
                        <Bug class="size-3" />
                        {{ t("ai.openDiagnostics") }}
                      </Button>
                    </div>
                  </div>
                </div>
              </div>
            </div>

            <div class="shrink-0 border-t border-hairline bg-overlay-1 px-4 py-3">
              <div class="mx-auto mb-1.5 flex w-full max-w-[860px] items-center justify-end">
                <Button
                  v-if="ai.activeConversationId && !aiDisabled"
                  variant="ghost"
                  size="sm"
                  class="h-6 gap-1 px-1.5 text-[10.5px] text-muted-foreground"
                  :disabled="Boolean(ai.activeRunId) || ai.compacting"
                  @click="compactContext"
                >
                  <Minimize2 class="size-3" />
                  {{ ai.compacting ? t("ai.compacting") : t("ai.compactContext") }}
                </Button>
              </div>
              <div class="mx-auto flex w-full max-w-[860px] items-end gap-2">
                <textarea
                  v-model="inputText"
                  rows="2"
                  class="scrollbar-thin min-h-[46px] max-h-[160px] flex-1 resize-none rounded-xl border border-hairline-strong bg-well px-3 py-2.5 text-[12.5px] leading-relaxed text-foreground outline-none transition-colors placeholder:text-muted-foreground focus:border-signal/40 focus:ring-2 focus:ring-signal/10 disabled:cursor-not-allowed disabled:opacity-50"
                  :placeholder="t('ai.inputPlaceholder')"
                  :disabled="aiDisabled"
                  @keydown="handleKeydown"
                />
                <Button
                  v-if="ai.activeRunId"
                  variant="outline"
                  size="sm"
                  class="h-9 shrink-0 gap-1.5 px-3 text-[12px]"
                  @click="stop"
                >
                  <Square class="size-3.5" />
                  {{ t("ai.stop") }}
                </Button>
                <Button
                  v-else
                  size="sm"
                  class="h-9 shrink-0 gap-1.5 px-3 text-[12px]"
                  :disabled="!canSend"
                  @click="send"
                >
                  <Send class="size-3.5" />
                  {{ t("ai.send") }}
                </Button>
              </div>
            </div>
          </template>
        </main>
      </div>
    </template>

    <AiReportsPanel
      v-else-if="activeTab === 'reports'"
      @open-history="(historyId) => emit('open-automation-history', historyId)"
    />
    <AiAuditPanel v-else-if="activeTab === 'audit'" />
    <AiDiagnosticsPanel v-else />

    <ApprovalDialog :request="ai.pendingApproval" @respond="onApproval" />

    <AlertDialog :open="Boolean(deleteTarget)">
      <AlertDialogContent
        class="border-glass-border bg-[color:var(--glass-strong)] backdrop-blur-2xl"
      >
        <AlertDialogHeader>
          <AlertDialogTitle>{{ t("ai.deleteConversation") }}</AlertDialogTitle>
          <AlertDialogDescription>{{ t("ai.deleteConversationConfirm") }}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel @click="deleteTarget = null">{{
            t("common.cancel")
          }}</AlertDialogCancel>
          <Button class="gap-1.5" @click="confirmDeleteConversation">
            {{ t("ai.deleteConversation") }}
          </Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  </div>
</template>
