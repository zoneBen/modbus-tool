<script setup lang="ts">
import { Download, FileText, History, RefreshCw, Search, Trash2 } from "@lucide/vue";
import { onBeforeUnmount, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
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
import { Input } from "@/components/ui/input";
import { formatAiError } from "@/lib/ai-context";
import MarkdownView from "@/components/common/MarkdownView.vue";
import { formatTime } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { useAiStore } from "@/stores/ai";
import type { AiReportDetail, AiReportSummary } from "@/types/ai";

const emit = defineEmits<{ (event: "open-history", historyId: string): void }>();

const { t, locale } = useI18n();
const ai = useAiStore();
const deleteTarget = ref<AiReportSummary | null>(null);
const exportingPdf = ref(false);
let searchTimer: ReturnType<typeof setTimeout> | null = null;

function onSearchInput(value: string | number): void {
  const text = String(value);
  ai.reportQuery = text;
  if (searchTimer) clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    void ai.refreshReports(text);
  }, 250);
}

function reportMarkdown(report: AiReportDetail): string {
  const sections = [
    `# ${report.title || "诊断报告"}`,
    `## ${t("ai.reports.problem")}\n\n${report.problem || "—"}`,
    `## ${t("ai.reports.rootCause")}\n\n${report.rootCause || "—"}`,
    `## ${t("ai.reports.summary")}\n\n${report.summary || "—"}`,
    `## ${t("ai.reports.content")}\n\n${report.content || "—"}`,
  ];
  if (report.relatedAlertIds.length) {
    sections.push(
      `## ${t("ai.reports.relatedAlerts")}\n\n${report.relatedAlertIds.map((id) => `- ${id}`).join("\n")}`,
    );
  }
  if (report.relatedHistoryIds.length) {
    sections.push(
      `## ${t("ai.reports.relatedHistory")}\n\n${report.relatedHistoryIds.map((id) => `- ${id}`).join("\n")}`,
    );
  }
  return `${sections.join("\n\n")}\n`;
}

function safeReportName(title: string): string {
  return (title || "ai-report").replace(/[\\/:*?"<>|]/g, "_").slice(0, 48);
}

async function exportReport(): Promise<void> {
  const report = ai.selectedReport;
  if (!report) return;
  const saved = await ipc.saveTextFile(
    `${safeReportName(report.title)}.md`,
    reportMarkdown(report),
    "md",
  );
  if (saved) toast.success(t("ai.reports.exported"));
}

async function exportPdf(): Promise<void> {
  const report = ai.selectedReport;
  if (!report || exportingPdf.value) return;
  const path = await ipc.pickSavePath(`${safeReportName(report.title)}.pdf`);
  if (!path) return;
  exportingPdf.value = true;
  try {
    await ipc.toolMdPdf(
      {
        markdown: reportMarkdown(report),
        title: report.title || "诊断报告",
        subtitle: report.problem || "",
        author: t("ai.reports.pdfAuthor"),
        date: new Date(report.createdAtMs).toISOString().slice(0, 10),
        kicker: t("ai.reports.pdfKicker"),
        footer: "",
        style: "technical",
        paper: "a4",
        locale: locale.value,
        landscape: false,
        cover: false,
        toc: true,
        headerFooter: false,
      },
      path,
    );
    toast.success(t("ai.reports.pdfExported"));
  } catch (error: unknown) {
    toast.error(t("ai.reports.pdfFailed"), { description: formatAiError(error) });
  } finally {
    exportingPdf.value = false;
  }
}

async function confirmDelete(): Promise<void> {
  const target = deleteTarget.value;
  deleteTarget.value = null;
  if (!target) return;
  try {
    await ai.deleteReport(target.id);
    toast.success(t("ai.reports.deleted"));
  } catch (error: unknown) {
    toast.error(t("ai.reports.deleted"), { description: formatAiError(error) });
  }
}

onMounted(() => {
  void ai.refreshReports();
});

onBeforeUnmount(() => {
  if (searchTimer) clearTimeout(searchTimer);
});
</script>

<template>
  <div class="flex min-h-0 min-w-0 flex-1">
    <aside class="flex w-[290px] shrink-0 flex-col border-r border-hairline bg-overlay-1">
      <div class="space-y-2 border-b border-hairline p-3">
        <div class="relative">
          <Search
            class="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground"
          />
          <Input
            :model-value="ai.reportQuery"
            class="h-8 rounded-md border-hairline-strong bg-well pl-8 text-[11.5px]"
            :placeholder="t('ai.reports.searchPlaceholder')"
            @update:model-value="onSearchInput"
          />
        </div>
        <div class="flex items-center justify-between text-[11px] text-muted-foreground">
          <span>{{ t("ai.tabs.reports") }} · {{ ai.reports.length }}</span>
          <button
            type="button"
            class="flex items-center gap-1 rounded-md px-1.5 py-0.5 hover:bg-overlay-2 hover:text-foreground"
            @click="ai.refreshReports()"
          >
            <RefreshCw class="size-3" />
          </button>
        </div>
      </div>
      <div class="scrollbar-thin min-h-0 flex-1 overflow-y-auto p-2">
        <p v-if="ai.reportsError" class="px-2 py-3 text-[11px] text-error">{{ ai.reportsError }}</p>
        <p
          v-else-if="!ai.reports.length"
          class="px-2 py-6 text-center text-[11.5px] leading-relaxed text-muted-foreground"
        >
          {{ ai.reportQuery.trim() ? t("ai.reports.noMatch") : t("ai.reports.empty") }}
        </p>
        <div v-else class="space-y-1">
          <button
            v-for="report in ai.reports"
            :key="report.id"
            type="button"
            class="group w-full rounded-lg border px-3 py-2 text-left transition-colors"
            :class="
              ai.selectedReport?.id === report.id
                ? 'border-signal/35 bg-signal/10'
                : 'border-transparent hover:border-hairline hover:bg-overlay-2'
            "
            @click="ai.openReport(report.id)"
          >
            <p class="truncate text-[12px] font-medium text-foreground">{{ report.title }}</p>
            <p class="mt-0.5 line-clamp-2 text-[11px] leading-relaxed text-muted-foreground">
              {{ report.problem || report.summary }}
            </p>
            <p class="numeric mt-1 text-[10px] text-muted-foreground">
              {{ formatTime(report.createdAtMs) }}
            </p>
          </button>
        </div>
      </div>
    </aside>

    <section class="scrollbar-thin min-h-0 flex-1 overflow-y-auto">
      <div v-if="!ai.selectedReport" class="flex h-full items-center justify-center p-8">
        <div class="max-w-[360px] text-center">
          <div
            class="mx-auto mb-3 flex size-11 items-center justify-center rounded-2xl border border-hairline bg-overlay-2"
          >
            <FileText class="size-5 text-muted-foreground" />
          </div>
          <p class="text-[12.5px] font-medium text-foreground">{{ t("ai.reports.empty") }}</p>
        </div>
      </div>
      <div v-else class="mx-auto max-w-[820px] space-y-4 px-6 py-5">
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="min-w-0">
            <h2 class="text-[15px] font-semibold tracking-tight">{{ ai.selectedReport.title }}</h2>
            <p class="numeric mt-1 text-[11px] text-muted-foreground">
              {{ formatTime(ai.selectedReport.createdAtMs) }}
            </p>
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              class="h-8 gap-1.5 px-3 text-[11px]"
              @click="exportReport"
            >
              <Download class="size-3.5" />
              {{ t("ai.reports.export") }}
            </Button>
            <Button
              variant="outline"
              size="sm"
              class="h-8 gap-1.5 px-3 text-[11px]"
              :disabled="exportingPdf"
              @click="exportPdf"
            >
              <FileText class="size-3.5" />
              {{ exportingPdf ? t("ai.reports.exportingPdf") : t("ai.reports.exportPdf") }}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              class="h-8 gap-1.5 px-2 text-[11px] text-muted-foreground"
              @click="deleteTarget = ai.selectedReport"
            >
              <Trash2 class="size-3.5" />
              {{ t("ai.reports.delete") }}
            </Button>
          </div>
        </div>

        <div class="grid gap-3">
          <div class="rounded-xl border border-hairline bg-overlay-1 p-4">
            <p class="text-[10.5px] font-medium uppercase tracking-wide text-muted-foreground">
              {{ t("ai.reports.problem") }}
            </p>
            <p class="mt-1.5 whitespace-pre-wrap text-[12.5px] leading-relaxed text-foreground">
              {{ ai.selectedReport.problem || "—" }}
            </p>
          </div>
          <div class="rounded-xl border border-hairline bg-overlay-1 p-4">
            <p class="text-[10.5px] font-medium uppercase tracking-wide text-muted-foreground">
              {{ t("ai.reports.rootCause") }}
            </p>
            <p class="mt-1.5 whitespace-pre-wrap text-[12.5px] leading-relaxed text-foreground">
              {{ ai.selectedReport.rootCause || "—" }}
            </p>
          </div>
          <div class="rounded-xl border border-hairline bg-overlay-1 p-4">
            <p class="text-[10.5px] font-medium uppercase tracking-wide text-muted-foreground">
              {{ t("ai.reports.summary") }}
            </p>
            <p class="mt-1.5 whitespace-pre-wrap text-[12.5px] leading-relaxed text-foreground">
              {{ ai.selectedReport.summary || "—" }}
            </p>
          </div>
          <div class="rounded-xl border border-hairline bg-overlay-1 p-4">
            <p class="text-[10.5px] font-medium uppercase tracking-wide text-muted-foreground">
              {{ t("ai.reports.content") }}
            </p>
            <MarkdownView class="mt-2" :source="ai.selectedReport.content || '—'" />
          </div>
        </div>

        <div
          v-if="
            ai.selectedReport.relatedAlertIds.length || ai.selectedReport.relatedHistoryIds.length
          "
          class="flex flex-wrap gap-3"
        >
          <div
            v-if="ai.selectedReport.relatedAlertIds.length"
            class="rounded-xl border border-hairline bg-overlay-1 p-4"
          >
            <p class="text-[10.5px] font-medium uppercase tracking-wide text-muted-foreground">
              {{ t("ai.reports.relatedAlerts") }}
            </p>
            <div class="mt-2 flex flex-wrap gap-1.5">
              <span
                v-for="alertId in ai.selectedReport.relatedAlertIds"
                :key="alertId"
                class="rounded-full border border-hairline bg-well px-2 py-0.5 font-mono text-[10.5px] text-muted-foreground"
              >
                {{ alertId }}
              </span>
            </div>
          </div>
          <div
            v-if="ai.selectedReport.relatedHistoryIds.length"
            class="rounded-xl border border-hairline bg-overlay-1 p-4"
          >
            <p class="text-[10.5px] font-medium uppercase tracking-wide text-muted-foreground">
              {{ t("ai.reports.relatedHistory") }}
            </p>
            <div class="mt-2 flex flex-wrap gap-1.5">
              <button
                v-for="historyId in ai.selectedReport.relatedHistoryIds"
                :key="historyId"
                type="button"
                class="flex items-center gap-1 rounded-full border border-signal/25 bg-signal/10 px-2 py-0.5 font-mono text-[10.5px] text-signal transition-colors hover:bg-signal/20"
                @click="emit('open-history', historyId)"
              >
                <History class="size-3" />
                {{ historyId }}
              </button>
            </div>
          </div>
        </div>
      </div>
    </section>

    <AlertDialog :open="Boolean(deleteTarget)">
      <AlertDialogContent
        class="border-glass-border bg-[color:var(--glass-strong)] backdrop-blur-2xl"
      >
        <AlertDialogHeader>
          <AlertDialogTitle>{{ t("ai.reports.delete") }}</AlertDialogTitle>
          <AlertDialogDescription>{{ t("ai.reports.deleteConfirm") }}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel @click="deleteTarget = null">{{
            t("common.cancel")
          }}</AlertDialogCancel>
          <Button class="gap-1.5" @click="confirmDelete">{{ t("ai.reports.delete") }}</Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  </div>
</template>
