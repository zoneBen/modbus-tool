<script setup lang="ts">
import { Download, RefreshCw } from "@lucide/vue";
import { onMounted } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { Button } from "@/components/ui/button";
import { formatTime } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { useAiStore } from "@/stores/ai";
import type { AiAuditRecord } from "@/types/ai";

const { t } = useI18n();
const ai = useAiStore();

function callerLabel(caller: string): string {
  if (caller === "mcp") return t("ai.audit.callerMcp");
  return t("ai.audit.callerAssistant");
}

function statusLabel(status: string): string {
  if (status === "ok") return t("ai.audit.status.ok");
  if (status === "denied") return t("ai.audit.status.denied");
  return t("ai.audit.status.error");
}

function approvedLabel(record: AiAuditRecord): string {
  if (record.approved === true) return t("ai.audit.approvedYes");
  if (record.approved === false) return t("ai.audit.approvedNo");
  return t("ai.audit.approvedNone");
}

function riskLabel(risk: string): string {
  switch (risk) {
    case "read":
      return t("ai.risk.read");
    case "active":
      return t("ai.risk.active");
    case "write":
      return t("ai.risk.write");
    case "sensitive":
      return t("ai.risk.sensitive");
    default:
      return risk;
  }
}

function preview(value: unknown, max: number): string {
  let text: string;
  if (typeof value === "string") text = value;
  else {
    try {
      text = JSON.stringify(value);
    } catch {
      text = String(value);
    }
  }
  return text.length > max ? `${text.slice(0, max)}…` : text;
}

function csvCell(value: unknown): string {
  return `"${String(value ?? "").replace(/"/g, '""')}"`;
}

async function exportCsv(): Promise<void> {
  const headers = [
    t("ai.audit.columns.time"),
    t("ai.audit.columns.caller"),
    t("ai.audit.columns.tool"),
    t("ai.audit.columns.feature"),
    t("ai.audit.columns.risk"),
    t("ai.audit.columns.status"),
    t("ai.audit.columns.approved"),
    t("ai.audit.columns.elapsed"),
    t("ai.audit.columns.args"),
    t("ai.audit.columns.result"),
  ];
  const lines = [headers.map(csvCell).join(",")];
  for (const record of ai.audit) {
    lines.push(
      [
        new Date(record.createdAtMs).toISOString(),
        callerLabel(record.caller),
        record.toolName,
        record.feature,
        riskLabel(record.risk),
        statusLabel(record.status),
        approvedLabel(record),
        `${record.elapsedMs}ms`,
        JSON.stringify(record.arguments),
        record.result,
      ]
        .map(csvCell)
        .join(","),
    );
  }
  const saved = await ipc.saveTextFile("ai-audit.csv", `\uFEFF${lines.join("\r\n")}`, "csv");
  if (saved) toast.success(t("ai.audit.exported"));
}

onMounted(() => {
  void ai.refreshAudit();
});
</script>

<template>
  <div class="flex min-h-0 min-w-0 flex-1 flex-col">
    <div class="flex flex-wrap items-center gap-3 border-b border-hairline bg-overlay-1 px-5 py-3">
      <p class="min-w-0 flex-1 text-[11.5px] leading-relaxed text-muted-foreground">
        {{ t("ai.audit.hint") }}
      </p>
      <div class="flex shrink-0 items-center gap-2">
        <Button
          variant="ghost"
          size="sm"
          class="h-8 gap-1.5 px-2.5 text-[11px]"
          @click="ai.refreshAudit()"
        >
          <RefreshCw class="size-3.5" />
          {{ t("ai.audit.refresh") }}
        </Button>
        <Button
          variant="outline"
          size="sm"
          class="h-8 gap-1.5 px-3 text-[11px]"
          :disabled="!ai.audit.length"
          @click="exportCsv"
        >
          <Download class="size-3.5" />
          {{ t("ai.audit.export") }}
        </Button>
      </div>
    </div>

    <div class="scrollbar-thin min-h-0 flex-1 overflow-auto">
      <p v-if="ai.auditError" class="px-5 py-4 text-[12px] text-error">{{ ai.auditError }}</p>
      <div
        v-else-if="!ai.audit.length"
        class="flex h-full min-h-[220px] items-center justify-center p-8 text-[12px] text-muted-foreground"
      >
        {{ t("ai.audit.empty") }}
      </div>
      <table v-else class="w-full min-w-[980px] border-collapse text-left">
        <thead class="sticky top-0 z-10 bg-overlay-2">
          <tr class="text-[10.5px] uppercase tracking-wide text-muted-foreground">
            <th class="border-b border-hairline px-3 py-2 font-medium">
              {{ t("ai.audit.columns.time") }}
            </th>
            <th class="border-b border-hairline px-3 py-2 font-medium">
              {{ t("ai.audit.columns.caller") }}
            </th>
            <th class="border-b border-hairline px-3 py-2 font-medium">
              {{ t("ai.audit.columns.tool") }}
            </th>
            <th class="border-b border-hairline px-3 py-2 font-medium">
              {{ t("ai.audit.columns.feature") }}
            </th>
            <th class="border-b border-hairline px-3 py-2 font-medium">
              {{ t("ai.audit.columns.risk") }}
            </th>
            <th class="border-b border-hairline px-3 py-2 font-medium">
              {{ t("ai.audit.columns.status") }}
            </th>
            <th class="border-b border-hairline px-3 py-2 font-medium">
              {{ t("ai.audit.columns.approved") }}
            </th>
            <th class="border-b border-hairline px-3 py-2 font-medium">
              {{ t("ai.audit.columns.elapsed") }}
            </th>
            <th class="border-b border-hairline px-3 py-2 font-medium">
              {{ t("ai.audit.columns.args") }}
            </th>
            <th class="border-b border-hairline px-3 py-2 font-medium">
              {{ t("ai.audit.columns.result") }}
            </th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="record in ai.audit"
            :key="record.id"
            class="border-b border-hairline align-top text-[11.5px] transition-colors hover:bg-overlay-1"
          >
            <td class="numeric whitespace-nowrap px-3 py-2 text-muted-foreground">
              {{ formatTime(record.createdAtMs) }}
            </td>
            <td class="whitespace-nowrap px-3 py-2 text-muted-foreground">
              {{ callerLabel(record.caller) }}
            </td>
            <td class="whitespace-nowrap px-3 py-2 font-mono text-foreground">
              {{ record.toolName }}
            </td>
            <td class="whitespace-nowrap px-3 py-2 text-muted-foreground">{{ record.feature }}</td>
            <td class="whitespace-nowrap px-3 py-2">
              <span
                class="rounded-full border px-1.5 py-0.5 text-[10px]"
                :class="
                  record.risk === 'write' || record.risk === 'sensitive'
                    ? 'border-warn/30 bg-warn/10 text-warn'
                    : 'border-hairline bg-well text-muted-foreground'
                "
              >
                {{ riskLabel(record.risk) }}
              </span>
            </td>
            <td class="whitespace-nowrap px-3 py-2">
              <span
                :class="
                  record.status === 'ok'
                    ? 'text-signal'
                    : record.status === 'denied'
                      ? 'text-warn'
                      : 'text-error'
                "
              >
                {{ statusLabel(record.status) }}
              </span>
            </td>
            <td class="whitespace-nowrap px-3 py-2 text-muted-foreground">
              {{ approvedLabel(record) }}
            </td>
            <td class="numeric whitespace-nowrap px-3 py-2 text-muted-foreground">
              {{ record.elapsedMs }} ms
            </td>
            <td class="max-w-[220px] px-3 py-2 font-mono text-[10.5px] text-muted-foreground">
              {{ preview(record.arguments, 160) }}
            </td>
            <td class="max-w-[280px] px-3 py-2 font-mono text-[10.5px] text-muted-foreground">
              {{ preview(record.result, 200) }}
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>
