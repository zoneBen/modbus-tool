<script setup lang="ts">
import { Crosshair, Download, RefreshCw } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import { useAutomationStore } from "@/stores/automation";
import { useSettingsStore } from "@/stores/settings";
import type { HistoryRecord, HostAuditRecord } from "@/types/automation";

const open = defineModel<boolean>("open", { default: false });
const props = defineProps<{ historyId: string | null }>();
const emit = defineEmits<{ (event: "changed"): void }>();

const { t } = useI18n();
const automation = useAutomationStore();
const settings = useSettingsStore();

const record = ref<HistoryRecord | null>(null);
const logs = ref<Record<string, string>>({});
const audit = ref<HostAuditRecord[]>([]);
const selectedHost = ref("");
const selectedLog = ref("");
const loading = ref(false);
const error = ref<string | null>(null);
const busy = ref<string | null>(null);

const hosts = computed(() => {
  const set = new Set<string>();
  for (const item of audit.value) if (item.hostIp) set.add(item.hostIp);
  for (const host of record.value?.result?.hosts ?? []) if (host.ip) set.add(host.ip);
  if (!set.size) for (const host of record.value?.selectedHosts ?? []) set.add(host);
  return Array.from(set);
});
const filteredAudit = computed(() =>
  selectedHost.value
    ? audit.value.filter((item) => item.hostIp === selectedHost.value)
    : audit.value,
);
const logFiles = computed(() => Object.keys(logs.value).sort());
const activeLog = computed(() => logs.value[selectedLog.value] ?? "");
const paramsText = computed(() =>
  record.value ? JSON.stringify(record.value.params ?? {}, null, 2) : "{}",
);

function formatTime(value: number): string {
  if (!value) return "—";
  return new Intl.DateTimeFormat(undefined, {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  }).format(new Date(value));
}

function statusText(status: string): string {
  if (status === "success" || status === "ok" || status === "changed") return status;
  if (status === "failed" || status === "error") return status;
  return status;
}

async function load(): Promise<void> {
  if (!props.historyId) return;
  loading.value = true;
  error.value = null;
  record.value = null;
  logs.value = {};
  audit.value = [];
  selectedHost.value = "";
  try {
    record.value = await automation.getHistory(props.historyId);
    const [hostLogs, auditRecords] = await Promise.all([
      automation.historyHostLogs(props.historyId).catch(() => ({})),
      automation.hostAudit(props.historyId).catch(() => []),
    ]);
    logs.value = hostLogs;
    audit.value = auditRecords;
    selectedLog.value = Object.keys(hostLogs).sort()[0] ?? "";
  } catch (cause: unknown) {
    error.value = toolErrorText(t, cause);
  } finally {
    loading.value = false;
  }
}

watch(
  () => [open.value, props.historyId] as const,
  ([isOpen]) => {
    if (isOpen) void load();
  },
);

async function exportPackage(): Promise<void> {
  if (!props.historyId || busy.value) return;
  const path = await ipc.pickSavePath(`history-${props.historyId}.zip`);
  if (!path) return;
  busy.value = "export";
  try {
    await automation.exportHistoryPackage(props.historyId, path);
    toast.success(t("automation.history.exportSuccess"));
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busy.value = null;
  }
}

async function retryUpload(): Promise<void> {
  if (!props.historyId || busy.value) return;
  busy.value = "upload";
  try {
    await automation.retryHistoryUpload(props.historyId, settings.automationServerUrl);
    toast.success(t("automation.history.uploadSuccess"));
    await load();
    emit("changed");
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busy.value = null;
  }
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="max-h-[92vh] gap-0 overflow-hidden border-hairline-strong bg-[color:var(--glass-strong)] p-0 backdrop-blur-2xl sm:max-w-[1040px]"
    >
      <DialogHeader class="border-b border-hairline px-5 py-3.5">
        <DialogTitle class="flex items-center gap-2 text-[13.5px]">
          <span
            class="flex size-7 items-center justify-center rounded-lg border border-warn/25 bg-warn/10 text-warn"
          >
            <Crosshair class="size-3.5" />
          </span>
          {{ t("automation.history.detail") }}
        </DialogTitle>
        <DialogDescription class="truncate text-[11px] text-muted-foreground">
          {{ record?.projectName || "—" }} · {{ record?.taskName || record?.taskCode }} ·
          {{ record?.command }}
        </DialogDescription>
      </DialogHeader>

      <div class="scrollbar-thin max-h-[calc(92vh-108px)] space-y-3.5 overflow-y-auto px-5 py-4">
        <p
          v-if="error"
          class="rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
        >
          {{ error }}
        </p>
        <p v-else-if="loading" class="text-[11px] text-muted-foreground">
          {{ t("automation.common.loading") }}
        </p>

        <template v-else-if="record">
          <div
            class="grid gap-2 rounded-xl border border-hairline bg-well-soft p-3 text-[11px] sm:grid-cols-4"
          >
            <div>
              <p class="text-[10px] text-muted-foreground">{{ t("automation.history.project") }}</p>
              <p class="mt-0.5 truncate font-medium">{{ record.projectName || "—" }}</p>
            </div>
            <div>
              <p class="text-[10px] text-muted-foreground">{{ t("automation.history.status") }}</p>
              <p class="mt-0.5 font-medium">{{ statusText(record.status) }}</p>
            </div>
            <div>
              <p class="text-[10px] text-muted-foreground">{{ t("automation.history.started") }}</p>
              <p class="numeric mt-0.5">{{ formatTime(record.startedAtMs) }}</p>
            </div>
            <div>
              <p class="text-[10px] text-muted-foreground">
                {{ t("automation.history.finished") }}
              </p>
              <p class="numeric mt-0.5">{{ formatTime(record.finishedAtMs) }}</p>
            </div>
            <div class="sm:col-span-2">
              <p class="text-[10px] text-muted-foreground">{{ t("automation.history.hosts") }}</p>
              <p class="numeric mt-0.5 break-all">
                {{ record.selectedHosts.join(", ") || "—" }}
              </p>
            </div>
            <div>
              <p class="text-[10px] text-muted-foreground">{{ t("automation.history.command") }}</p>
              <p class="numeric mt-0.5 truncate">{{ record.command }}</p>
            </div>
            <div>
              <p class="text-[10px] text-muted-foreground">{{ t("automation.history.logFile") }}</p>
              <p class="mt-0.5">
                {{
                  record.logUploaded
                    ? t("automation.history.uploadOk")
                    : t("automation.history.uploadPending")
                }}
              </p>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              class="h-8 gap-1.5 text-[11px]"
              :disabled="busy !== null"
              @click="exportPackage"
            >
              <Download class="size-3.5" />
              {{ t("automation.history.exportPackage") }}
            </Button>
            <Button
              variant="outline"
              size="sm"
              class="h-8 gap-1.5 text-[11px]"
              :disabled="busy !== null || !settings.automationServerUrl"
              @click="retryUpload"
            >
              <RefreshCw class="size-3.5" :class="{ 'animate-spin': busy === 'upload' }" />
              {{
                busy === "upload"
                  ? t("automation.history.uploadRetrying")
                  : t("automation.history.retryUpload")
              }}
            </Button>
            <Button variant="ghost" size="sm" class="h-8 gap-1.5 text-[11px]" @click="open = false">
              {{ t("automation.history.close") }}
            </Button>
          </div>

          <details class="rounded-xl border border-hairline bg-well-soft p-3" open>
            <summary class="cursor-pointer text-[11.5px] font-medium">
              {{ t("automation.history.params") }}
            </summary>
            <pre
              class="scrollbar-thin mt-2 max-h-40 overflow-auto rounded-lg bg-well p-2 font-mono text-[10.5px] text-muted-foreground"
              >{{ paramsText }}</pre>
          </details>

          <section class="space-y-2">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <h3 class="text-[12px] font-semibold">{{ t("automation.history.audit") }}</h3>
              <label class="flex items-center gap-1.5 text-[10.5px] text-muted-foreground">
                <span>{{ t("automation.history.filterHost") }}</span>
                <select
                  v-model="selectedHost"
                  class="h-7 rounded-md border border-hairline bg-well px-2 text-[11px] text-foreground outline-none"
                >
                  <option value="">{{ t("automation.history.allHosts") }}</option>
                  <option v-for="host in hosts" :key="host" :value="host">{{ host }}</option>
                </select>
              </label>
            </div>
            <p
              v-if="!filteredAudit.length"
              class="rounded-lg border border-dashed border-hairline px-3 py-4 text-center text-[11px] text-muted-foreground"
            >
              {{ t("automation.history.auditEmpty") }}
            </p>
            <div v-else class="scrollbar-thin max-h-[320px] space-y-1.5 overflow-y-auto">
              <article
                v-for="item in filteredAudit"
                :key="item.id"
                class="rounded-lg border border-hairline bg-well-soft px-3 py-2"
              >
                <div class="flex flex-wrap items-center gap-x-2 gap-y-1 text-[10.5px]">
                  <span class="numeric text-muted-foreground">{{
                    formatTime(item.timestampMs)
                  }}</span>
                  <span
                    class="rounded-full border px-1.5 py-0.5 text-[9.5px]"
                    :class="
                      item.status === 'failed' || item.status === 'error'
                        ? 'border-error/30 bg-error/10 text-error'
                        : item.status === 'ok' ||
                            item.status === 'success' ||
                            item.status === 'changed'
                          ? 'border-signal/25 bg-signal/10 text-signal'
                          : 'border-hairline bg-well text-muted-foreground'
                    "
                  >
                    {{ item.status }}
                  </span>
                  <span class="numeric text-muted-foreground">{{ item.hostIp }}</span>
                  <span class="min-w-0 flex-1 truncate font-medium">
                    <template v-if="item.taskName">{{ item.taskName }} / </template
                    >{{ item.stepLabel }}
                  </span>
                  <span v-if="item.hostCode" class="numeric text-[9.5px] text-muted-foreground">
                    {{ item.hostCode }}
                  </span>
                </div>
                <p v-if="item.reason" class="mt-1 text-[10px] text-muted-foreground">
                  {{ t("automation.history.reason") }}: {{ item.reason }}
                </p>
                <p v-if="item.error" class="mt-1 whitespace-pre-wrap text-[10px] text-error">
                  {{ item.error }}
                </p>
                <details v-if="item.stdoutTail" class="mt-1">
                  <summary class="cursor-pointer text-[10px] text-muted-foreground">
                    {{ t("automation.history.stdoutTail") }}
                  </summary>
                  <pre
                    class="scrollbar-thin mt-1 max-h-36 overflow-auto rounded bg-well p-1.5 font-mono text-[10px] text-muted-foreground"
                    >{{ item.stdoutTail }}</pre>
                </details>
              </article>
            </div>
          </section>

          <section class="space-y-2">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <h3 class="text-[12px] font-semibold">{{ t("automation.history.hostLogs") }}</h3>
              <select
                v-if="logFiles.length"
                v-model="selectedLog"
                class="h-7 max-w-[320px] rounded-md border border-hairline bg-well px-2 text-[10.5px] text-foreground outline-none"
              >
                <option v-for="file in logFiles" :key="file" :value="file">{{ file }}</option>
              </select>
            </div>
            <pre
              v-if="logFiles.length"
              class="scrollbar-thin max-h-[260px] overflow-auto whitespace-pre-wrap rounded-lg border border-hairline bg-[#08101a] p-3 font-mono text-[10.5px] leading-relaxed text-[#b7f5d2]"
              >{{ activeLog }}</pre>
            <details v-else class="rounded-xl border border-hairline bg-well-soft p-3">
              <summary class="cursor-pointer text-[11px]">
                {{ t("automation.history.output") }}
              </summary>
              <pre
                class="scrollbar-thin mt-2 max-h-52 overflow-auto whitespace-pre-wrap font-mono text-[10.5px] text-muted-foreground"
                >{{ record.outputLog || "—" }}</pre>
            </details>
          </section>
        </template>
      </div>
    </DialogContent>
  </Dialog>
</template>
