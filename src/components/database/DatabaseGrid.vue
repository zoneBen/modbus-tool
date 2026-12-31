<script setup lang="ts">
import { Check, Copy } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { copyText } from "@/lib/clipboard";
import type { DbCell, DbQueryResult } from "@/types/database";

const props = withDefaults(
  defineProps<{
    result: DbQueryResult | null;
    loading?: boolean;
    emptyLabel?: string;
    editable?: boolean;
    primaryKeys?: string[];
    showTruncated?: boolean;
    selectedRow?: number | null;
  }>(),
  {
    loading: false,
    emptyLabel: "",
    editable: false,
    primaryKeys: () => [],
    showTruncated: true,
    selectedRow: null,
  },
);

const emit = defineEmits<{
  (
    event: "edit",
    payload: { rowIndex: number; column: string; value: string | null; row: DbCell[] },
  ): void;
  (
    event: "contextmenu",
    payload: { event: MouseEvent; rowIndex: number; columnIndex: number },
  ): void;
  (event: "select", rowIndex: number): void;
}>();

const { t } = useI18n();
const copied = ref<string | null>(null);
const editing = ref<{ row: number; column: number; value: string } | null>(null);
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
const numericKinds = new Set(["int", "float", "decimal"]);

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

async function startEdit(rowIndex: number, columnIndex: number, cell: DbCell): Promise<void> {
  if (!props.editable || cell.kind === "bytes") return;
  editing.value = {
    row: rowIndex,
    column: columnIndex,
    value: cell.text ?? "",
  };
}

function commitEdit(): void {
  const current = editing.value;
  if (!current) return;
  const row = rows.value[current.row];
  const column = columns.value[current.column];
  const cell = row?.[current.column];
  if (!row || !column || !cell) {
    editing.value = null;
    return;
  }
  const next = current.value;
  if (cell.text === null && next === "") {
    editing.value = null;
    return;
  }
  if (cell.text === next) {
    editing.value = null;
    return;
  }
  editing.value = null;
  emit("edit", {
    rowIndex: current.row,
    column: column.name,
    value: next,
    row,
  });
}

function cancelEdit(): void {
  editing.value = null;
}

function onDoubleClick(rowIndex: number, columnIndex: number, cell: DbCell): void {
  if (props.editable) {
    void startEdit(rowIndex, columnIndex, cell);
  } else {
    void copyCell(cell, rowIndex, columnIndex);
  }
}

function onContextMenu(event: MouseEvent, rowIndex: number, columnIndex: number): void {
  event.preventDefault();
  emit("contextmenu", { event, rowIndex, columnIndex });
}

watch(
  () => props.result,
  () => {
    editing.value = null;
  },
);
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
      <span v-if="showTruncated && result.truncated" class="text-warn">{{
        t("database.truncated")
      }}</span>
      <span class="ml-auto">
        {{ editable ? t("database.doubleClickEdit") : t("database.doubleClickCopy") }}
      </span>
      <span v-if="editable && !primaryKeys.length" class="text-warn">
        {{ t("database.noPrimaryKey") }}
      </span>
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
              <p class="flex items-center gap-1 text-[10.5px] text-foreground">
                {{ column.name }}
                <span
                  v-if="primaryKeys.includes(column.name)"
                  class="rounded border border-warn/25 bg-warn/10 px-1 text-[8px] text-warn"
                >
                  PK
                </span>
              </p>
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
            class="cursor-pointer border-b border-hairline/60 last:border-0 hover:bg-overlay-1"
            :class="selectedRow === rowIndex ? 'bg-rx/10 hover:bg-rx/10' : ''"
            @click="emit('select', rowIndex)"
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
              @contextmenu="onContextMenu($event, rowIndex, columnIndex)"
            >
              <div
                v-if="editing?.row === rowIndex && editing.column === columnIndex"
                class="min-w-[100px]"
              >
                <input
                  autofocus
                  v-model="editing.value"
                  class="numeric w-full rounded border border-signal/50 bg-well px-1 py-0.5 text-[10.5px] text-foreground outline-none"
                  :placeholder="cell.text === null ? 'NULL' : ''"
                  @keydown.enter.prevent="commitEdit"
                  @keydown.esc.prevent="cancelEdit"
                  @blur="commitEdit"
                />
              </div>
              <div
                v-else
                class="group flex w-full items-center gap-1"
                :class="editable && cell.kind !== 'bytes' ? 'cursor-cell' : ''"
                :title="cell.text ?? 'NULL'"
                @dblclick="onDoubleClick(rowIndex, columnIndex, cell)"
              >
                <span
                  class="numeric block min-w-0 flex-1 truncate text-[10.5px]"
                  :class="[
                    cellTone[cell.kind] ?? 'text-foreground',
                    numericKinds.has(cell.kind) ? 'text-right' : '',
                  ]"
                >
                  {{ cell.text === null ? "NULL" : cell.text }}
                </span>
                <Check
                  v-if="copied === `${rowIndex}:${columnIndex}`"
                  class="size-2.5 shrink-0 text-signal"
                />
                <button
                  v-else
                  type="button"
                  class="shrink-0 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-60 hover:text-foreground"
                  :title="t('database.copyCell')"
                  @click.stop="copyCell(cell, rowIndex, columnIndex)"
                >
                  <Copy class="size-2.5" />
                </button>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>
