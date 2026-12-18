<script setup lang="ts">
import { Bug, Copy, ChevronDown, RefreshCw, Trash2 } from "@lucide/vue";
import { onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { Button } from "@/components/ui/button";
import { copyText } from "@/lib/clipboard";
import { formatAiError } from "@/lib/ai-context";
import { formatTime } from "@/lib/format";
import { useAiStore } from "@/stores/ai";
import type { AiDiagnosticRecord } from "@/types/ai";

const { t } = useI18n();
const ai = useAiStore();
const expandedId = ref<number | null>(null);

function kindLabel(kind: string): string {
  switch (kind) {
    case "empty_response":
      return t("ai.diagnostics.kinds.empty_response");
    case "provider_error":
      return t("ai.diagnostics.kinds.provider_error");
    case "timeout":
      return t("ai.diagnostics.kinds.timeout");
    case "max_steps":
      return t("ai.diagnostics.kinds.max_steps");
    case "agent_error":
      return t("ai.diagnostics.kinds.agent_error");
    default:
      return kind || t("ai.diagnostics.kinds.unknown");
  }
}

function kindClass(kind: string): string {
  switch (kind) {
    case "empty_response":
    case "provider_error":
      return "border-error/30 bg-error/10 text-error";
    case "timeout":
    case "max_steps":
      return "border-warn/30 bg-warn/10 text-warn";
    default:
      return "border-hairline bg-well text-muted-foreground";
  }
}

function detailObject(record: AiDiagnosticRecord): Record<string, unknown> {
  return record.detail && typeof record.detail === "object" && !Array.isArray(record.detail)
    ? (record.detail as Record<string, unknown>)
    : {};
}

function detailMeta(record: AiDiagnosticRecord): string {
  const detail = detailObject(record);
  const parts: string[] = [];
  if (typeof detail.protocol === "string" && detail.protocol) parts.push(detail.protocol);
  if (typeof detail.model === "string" && detail.model) parts.push(detail.model);
  if (typeof detail.baseUrl === "string" && detail.baseUrl) parts.push(detail.baseUrl);
  return parts.join(" · ");
}

function prettyDetail(record: AiDiagnosticRecord): string {
  try {
    return JSON.stringify(record.detail, null, 2);
  } catch {
    return String(record.detail);
  }
}

function toggle(record: AiDiagnosticRecord): void {
  expandedId.value = expandedId.value === record.id ? null : record.id;
}

async function copyRecord(record: AiDiagnosticRecord): Promise<void> {
  const text = `${record.message}\n\n${prettyDetail(record)}`;
  const ok = await copyText(text);
  if (ok) toast.success(t("ai.copied"));
  else toast.error(t("ai.copyFailed"));
}

async function clearAll(): Promise<void> {
  if (!window.confirm(t("ai.diagnostics.clearConfirm"))) return;
  try {
    await ai.clearDiagnostics();
  } catch (error: unknown) {
    toast.error(t("ai.diagnostics.clearFailed"), { description: formatAiError(error) });
  }
}

onMounted(() => {
  void ai.refreshDiagnostics();
});
</script>

<template>
  <div class="flex min-h-0 min-w-0 flex-1 flex-col">
    <div class="flex flex-wrap items-center gap-3 border-b border-hairline bg-overlay-1 px-5 py-3">
      <p class="min-w-0 flex-1 text-[11.5px] leading-relaxed text-muted-foreground">
        {{ t("ai.diagnostics.hint") }}
      </p>
      <div class="flex shrink-0 items-center gap-2">
        <Button
          variant="ghost"
          size="sm"
          class="h-8 gap-1.5 px-2.5 text-[11px]"
          @click="ai.refreshDiagnostics()"
        >
          <RefreshCw class="size-3.5" />
          {{ t("ai.diagnostics.refresh") }}
        </Button>
        <Button
          variant="outline"
          size="sm"
          class="h-8 gap-1.5 px-3 text-[11px] text-muted-foreground"
          :disabled="!ai.diagnostics.length"
          @click="clearAll"
        >
          <Trash2 class="size-3.5" />
          {{ t("ai.diagnostics.clear") }}
        </Button>
      </div>
    </div>

    <div class="scrollbar-thin min-h-0 flex-1 overflow-y-auto">
      <p v-if="ai.diagnosticsError" class="px-5 py-4 text-[12px] text-error">
        {{ ai.diagnosticsError }}
      </p>
      <div
        v-else-if="!ai.diagnostics.length"
        class="flex h-full min-h-[240px] items-center justify-center p-8"
      >
        <div class="max-w-[380px] text-center">
          <div
            class="mx-auto mb-3 flex size-11 items-center justify-center rounded-2xl border border-hairline bg-overlay-2"
          >
            <Bug class="size-5 text-muted-foreground" />
          </div>
          <p class="text-[12px] leading-relaxed text-muted-foreground">
            {{ t("ai.diagnostics.empty") }}
          </p>
        </div>
      </div>
      <div v-else class="mx-auto w-full max-w-[980px] space-y-2.5 px-5 py-4">
        <div
          v-for="record in ai.diagnostics"
          :key="record.id"
          class="rounded-xl border border-hairline bg-overlay-1"
        >
          <div class="flex flex-wrap items-start gap-2 px-4 py-3">
            <div class="flex min-w-0 flex-1 items-start gap-2.5">
              <span
                class="mt-0.5 shrink-0 rounded-full border px-2 py-0.5 text-[10px]"
                :class="kindClass(record.kind)"
              >
                {{ kindLabel(record.kind) }}
              </span>
              <div class="min-w-0">
                <p
                  class="whitespace-pre-wrap break-words text-[12px] leading-relaxed text-foreground"
                >
                  {{ record.message }}
                </p>
                <p class="numeric mt-1 text-[10.5px] text-muted-foreground">
                  {{ formatTime(record.createdAtMs) }}
                  <span v-if="detailMeta(record)"> · {{ detailMeta(record) }}</span>
                </p>
              </div>
            </div>
            <div class="flex shrink-0 items-center gap-1.5">
              <Button
                variant="ghost"
                size="sm"
                class="h-7 gap-1 px-2 text-[10.5px] text-muted-foreground"
                @click="copyRecord(record)"
              >
                <Copy class="size-3" />
                {{ t("ai.diagnostics.copyDetail") }}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                class="h-7 gap-1 px-2 text-[10.5px] text-muted-foreground"
                @click="toggle(record)"
              >
                <ChevronDown
                  class="size-3 transition-transform"
                  :class="{ 'rotate-180': expandedId === record.id }"
                />
                {{ t("ai.diagnostics.detail") }}
              </Button>
            </div>
          </div>
          <div v-if="expandedId === record.id" class="border-t border-hairline px-4 py-3">
            <pre
              class="scrollbar-thin max-h-[280px] overflow-auto whitespace-pre-wrap break-all rounded-md border border-hairline bg-well px-3 py-2 font-mono text-[11px] leading-relaxed text-foreground"
              >{{ prettyDetail(record) }}</pre>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
