<script setup lang="ts">
import { Download, Eye, RefreshCw, RotateCcw, Trash2 } from "@lucide/vue";
import { onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import HistoryDetailDialog from "@/components/automation/HistoryDetailDialog.vue";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import { useAutomationStore } from "@/stores/automation";
import { useSettingsStore } from "@/stores/settings";
import type { HistoryRecord } from "@/types/automation";

const props = defineProps<{ initialHistoryId?: string | null }>();

const { t } = useI18n();
const automation = useAutomationStore();
const settings = useSettingsStore();
const loading = ref(false);
const projectFilter = ref("");
const taskFilter = ref("");
const detailOpen = ref(false);
const detailId = ref<string | null>(null);
const busyId = ref<string | null>(null);

function formatTime(value: number): string {
  if (!value) return "—";
  return new Intl.DateTimeFormat(undefined, {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  }).format(new Date(value));
}

function statusLabel(status: string): string {
  if (status === "success") return t("automation.history.statusSuccess");
  if (status === "failed") return t("automation.history.statusFailed");
  if (status === "stopped") return t("automation.history.statusStopped");
  if (status === "running") return t("automation.history.statusRunning");
  return status;
}

async function refresh(page = automation.historyPage): Promise<void> {
  loading.value = true;
  try {
    await automation.refreshHistory({
      projectId: projectFilter.value || undefined,
      taskCode: taskFilter.value.trim() || undefined,
      page,
      size: automation.historySize,
    });
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    loading.value = false;
  }
}

function openDetail(historyId: string): void {
  detailId.value = historyId;
  detailOpen.value = true;
}

async function remove(record: HistoryRecord): Promise<void> {
  if (!window.confirm(t("automation.history.deleteConfirm"))) return;
  busyId.value = record.historyId;
  try {
    await automation.deleteHistory(record.historyId);
    toast.success(t("automation.common.delete"));
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busyId.value = null;
  }
}

async function exportPackage(record: HistoryRecord): Promise<void> {
  if (busyId.value) return;
  const path = await ipc.pickSavePath(`history-${record.historyId}.zip`);
  if (!path) return;
  busyId.value = record.historyId;
  try {
    await automation.exportHistoryPackage(record.historyId, path);
    toast.success(t("automation.history.exportSuccess"));
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busyId.value = null;
  }
}

async function retryUpload(record: HistoryRecord): Promise<void> {
  if (busyId.value) return;
  busyId.value = record.historyId;
  try {
    await automation.retryHistoryUpload(record.historyId, settings.automationServerUrl);
    toast.success(t("automation.history.uploadSuccess"));
    await refresh();
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busyId.value = null;
  }
}

function totalPages(): number {
  return Math.max(1, Math.ceil(automation.historyTotal / Math.max(1, automation.historySize)));
}

watch(
  () => props.initialHistoryId,
  (value) => {
    if (value) {
      openDetail(value);
    }
  },
);

onMounted(() => {
  void refresh(1);
  if (!automation.projects.length) void automation.refreshProjects().catch(() => undefined);
  if (props.initialHistoryId) openDetail(props.initialHistoryId);
});
</script>

<template>
  <section class="flex min-h-0 min-w-0 flex-1 flex-col p-3">
    <header class="mb-3 flex shrink-0 flex-wrap items-start justify-between gap-3">
      <div class="min-w-0">
        <h2 class="text-[14px] font-semibold tracking-tight">
          {{ t("automation.history.title") }}
        </h2>
        <p class="mt-0.5 text-[11px] text-muted-foreground">
          {{ t("automation.history.subtitle") }}
        </p>
      </div>
      <div class="flex shrink-0 flex-wrap items-center gap-1.5">
        <select
          v-model="projectFilter"
          class="h-8 max-w-[180px] rounded-lg border border-hairline-strong bg-well px-2 text-[11px] text-foreground outline-none"
          @change="refresh(1)"
        >
          <option value="">
            {{ t("automation.history.project") }}: {{ t("automation.history.allHosts") }}
          </option>
          <option v-for="project in automation.projects" :key="project.id" :value="project.id">
            {{ project.name }}
          </option>
        </select>
        <Input
          v-model="taskFilter"
          class="h-8 w-[150px] rounded-lg border-hairline-strong bg-well text-[11px]"
          :placeholder="t('automation.tasks.taskCode')"
          @keydown.enter="refresh(1)"
        />
        <Button
          variant="outline"
          size="sm"
          class="h-8 gap-1.5 text-[11px]"
          :disabled="loading"
          @click="refresh()"
        >
          <RefreshCw class="size-3.5" :class="{ 'animate-spin': loading }" />
          {{ t("automation.common.refresh") }}
        </Button>
      </div>
    </header>

    <div
      class="scrollbar-thin min-h-0 flex-1 overflow-y-auto rounded-xl border border-hairline bg-well-soft"
    >
      <div
        v-if="!automation.history.length"
        class="flex h-full min-h-[220px] flex-col items-center justify-center gap-2 p-8 text-center text-[11px] text-muted-foreground"
      >
        {{ t("automation.history.empty") }}
      </div>
      <table v-else class="min-w-full text-left text-[11px]">
        <thead
          class="sticky top-0 z-10 bg-well text-[10px] uppercase tracking-wider text-muted-foreground"
        >
          <tr>
            <th class="px-3 py-2 font-medium">{{ t("automation.history.task") }}</th>
            <th class="px-3 py-2 font-medium">{{ t("automation.history.project") }}</th>
            <th class="px-3 py-2 font-medium">{{ t("automation.history.hosts") }}</th>
            <th class="px-3 py-2 font-medium">{{ t("automation.history.started") }}</th>
            <th class="px-3 py-2 font-medium">{{ t("automation.common.status") }}</th>
            <th class="px-3 py-2 font-medium">{{ t("automation.history.uploadOk") }}</th>
            <th class="px-3 py-2 text-right font-medium">{{ t("automation.common.actions") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="record in automation.history"
            :key="record.historyId"
            class="border-t border-hairline transition-colors hover:bg-overlay-1"
          >
            <td class="max-w-[240px] px-3 py-2">
              <p class="truncate font-medium">{{ record.taskName || record.taskCode }}</p>
              <p class="numeric truncate text-[10px] text-muted-foreground">
                {{ record.command }} · {{ record.md5.slice(0, 8) }}
              </p>
            </td>
            <td class="max-w-[150px] truncate px-3 py-2 text-muted-foreground">
              {{ record.projectName || "—" }}
            </td>
            <td class="max-w-[180px] truncate px-3 py-2">
              <span class="numeric">{{ record.selectedHosts.length }}</span>
              <span class="ml-1 text-[10px] text-muted-foreground">
                {{ record.selectedHosts.slice(0, 2).join(", ") }}
                <template v-if="record.selectedHosts.length > 2">…</template>
              </span>
            </td>
            <td class="numeric whitespace-nowrap px-3 py-2 text-muted-foreground">
              {{ formatTime(record.startedAtMs) }}
            </td>
            <td class="px-3 py-2">
              <span
                class="rounded-full border px-2 py-0.5 text-[10px]"
                :class="
                  record.status === 'success'
                    ? 'border-signal/25 bg-signal/10 text-signal'
                    : record.status === 'failed'
                      ? 'border-error/30 bg-error/10 text-error'
                      : record.status === 'stopped'
                        ? 'border-warn/25 bg-warn/10 text-warn'
                        : 'border-hairline bg-well text-muted-foreground'
                "
              >
                {{ statusLabel(record.status) }}
              </span>
            </td>
            <td class="px-3 py-2 text-[10px] text-muted-foreground">
              {{
                record.logUploaded
                  ? t("automation.history.uploadOk")
                  : t("automation.history.uploadPending")
              }}
            </td>
            <td class="whitespace-nowrap px-3 py-2 text-right">
              <div class="inline-flex items-center gap-1">
                <Button
                  variant="ghost"
                  size="sm"
                  class="h-7 gap-1 px-1.5 text-[10.5px]"
                  @click="openDetail(record.historyId)"
                >
                  <Eye class="size-3" />
                  {{ t("automation.history.view") }}
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  class="h-7 gap-1 px-1.5 text-[10.5px]"
                  :disabled="busyId === record.historyId"
                  @click="exportPackage(record)"
                >
                  <Download class="size-3" />
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  class="h-7 gap-1 px-1.5 text-[10.5px]"
                  :disabled="busyId === record.historyId || !settings.automationServerUrl"
                  @click="retryUpload(record)"
                >
                  <RotateCcw class="size-3" />
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  class="h-7 gap-1 px-1.5 text-[10.5px] text-error"
                  :disabled="busyId === record.historyId"
                  @click="remove(record)"
                >
                  <Trash2 class="size-3" />
                </Button>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <footer
      class="mt-2 flex shrink-0 items-center justify-between gap-2 text-[10.5px] text-muted-foreground"
    >
      <span class="numeric">{{
        t("automation.history.total", { total: automation.historyTotal })
      }}</span>
      <div class="flex items-center gap-2">
        <Button
          variant="outline"
          size="sm"
          class="h-7 text-[10.5px]"
          :disabled="automation.historyPage <= 1 || loading"
          @click="refresh(automation.historyPage - 1)"
        >
          {{ t("automation.history.prev") }}
        </Button>
        <span class="numeric"
          >{{ t("automation.history.page", { page: automation.historyPage }) }} /
          {{ totalPages() }}</span
        >
        <Button
          variant="outline"
          size="sm"
          class="h-7 text-[10.5px]"
          :disabled="automation.historyPage >= totalPages() || loading"
          @click="refresh(automation.historyPage + 1)"
        >
          {{ t("automation.history.next") }}
        </Button>
      </div>
    </footer>

    <HistoryDetailDialog v-model:open="detailOpen" :history-id="detailId" @changed="refresh()" />
  </section>
</template>
