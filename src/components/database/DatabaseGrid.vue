<script setup lang="ts">
import { Check, Copy } from "@lucide/vue";
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { copyText } from "@/lib/clipboard";
import type { DbCell, DbQueryResult } from "@/types/database";

const props = withDefaults(
  defineProps<{
    result: DbQueryResult | null;
    loading?: boolean;
    emptyLabel?: string;
  }>(),
  { loading: false, emptyLabel: "" },
);

const { t } = useI18n();
const copied = ref<string | null>(null);
let timer: ReturnType<typeof setTimeout> | null = null;

const cellTone: Record<string, string> = {
  null: "text-muted-foreground/60 italic",
  int: "text-rx",
  float: "text-rx",
  decimal: "text-rx",
  text: "text-foreground",
  datetime: "text-sim",
  time: "text-sim",
  bytes: "text-warn",
  json: "text-signal",
};

const rows = computed(() => props.result?.rows ?? []);
const columns = computed(() => props.result?.columns ?? []);

async function copyCell(cell: DbCell, rowIndex: number, columnIndex: number): Promise<void> {
  if (cell.text === null) return;
  if (await copyText(cell.text)) {
    const key = `${rowIndex}:${columnIndex}`;
    copied.value = key;
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => {
      copied.value = null;
    }, 5000);
    toast.success(t("common.copiedShort"));
  } else {
    toast.error(t("tools.copyFailed"));
  }
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-hairline">
    <div
      v-if="result"
      class="flex flex-wrap items-center gap-2 border-b border-hairline px-3 py-1.5 text-[10px] text-muted-foreground"
    >
      <span class="numeric rounded border border-hairline bg-well px-1.5 py-0.5">
        {{ t("database.rows", { count: rows.length }) }}
      </span>
      <span class="numeric">{{ result.elapsedMs }} ms</span>
      <span v-if="result.statementKind === 'write'" class="numeric text-signal">
        {{ t("database.rowsAffected", { count: result.rowsAffected }) }}
      </span>
      <span v-if="result.lastInsertId !== undefined" class="numeric text-signal">
        {{ t("database.lastInsertId", { id: result.lastInsertId }) }}
      </span>
      <span v-if="result.truncated" class="text-warn">{{ t("database.truncated") }}</span>
      <span class="ml-auto">{{ t("database.doubleClickCopy") }}</span>
    </div>

    <div
      v-if="loading"
      class="flex flex-1 items-center justify-center text-[11px] text-muted-foreground"
    >
      {{ t("database.querying") }}
    </div>

    <div
      v-else-if="result && !columns.length"
      class="flex flex-1 items-center justify-center text-[11px] text-muted-foreground"
    >
      {{ t("database.writeResult", { count: result.rowsAffected }) }}
    </div>

    <div
      v-else-if="!result || !rows.length"
      class="flex flex-1 items-center justify-center text-[11px] text-muted-foreground"
    >
      {{ emptyLabel || t("database.emptyResult") }}
    </div>

    <div v-else class="scrollbar-thin min-h-0 flex-1 overflow-auto">
      <table class="w-full border-collapse text-[11px]">
        <thead class="sticky top-0 z-10 bg-surface">
          <tr class="border-b border-hairline">
            <th
              class="w-12 shrink-0 border-r border-hairline px-2 py-1.5 text-right text-[9px] font-normal text-muted-foreground"
            >
              #
            </th>
            <th
              v-for="column in columns"
              :key="column.name"
              class="min-w-[120px] border-r border-hairline px-2 py-1.5 text-left font-medium last:border-r-0"
            >
              <p class="text-[10.5px] text-foreground">{{ column.name }}</p>
              <p class="text-[8.5px] font-normal uppercase tracking-wide text-muted-foreground">
                {{ column.dataType }}
              </p>
            </th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="(row, rowIndex) in rows"
            :key="rowIndex"
            class="border-b border-hairline/60 last:border-0 hover:bg-overlay-1"
          >
            <td
              class="numeric border-r border-hairline/60 px-2 py-1 text-right text-[9px] text-muted-foreground"
            >
              {{ rowIndex + 1 }}
            </td>
            <td
              v-for="(cell, columnIndex) in row"
              :key="columnIndex"
              class="border-r border-hairline/60 px-2 py-1 last:border-r-0"
            >
              <button
                type="button"
                class="group flex w-full items-center gap-1 text-left"
                :title="cell.text ?? 'NULL'"
                @dblclick="copyCell(cell, rowIndex, columnIndex)"
              >
                <span
                  class="numeric block min-w-0 truncate text-[10.5px]"
                  :class="cellTone[cell.kind] ?? 'text-foreground'"
                >
                  {{ cell.text === null ? "NULL" : cell.text }}
                </span>
                <Check
                  v-if="copied === `${rowIndex}:${columnIndex}`"
                  class="size-2.5 shrink-0 text-signal"
                />
                <Copy v-else class="size-2.5 shrink-0 opacity-0 group-hover:opacity-40" />
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>
