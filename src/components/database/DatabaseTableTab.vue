<script setup lang="ts">
import {
  ChevronLeft,
  ChevronRight,
  ChevronsLeft,
  ChevronsRight,
  Plus,
  RefreshCw,
  Table2,
  Trash2,
} from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import DatabaseGrid from "@/components/database/DatabaseGrid.vue";
import DatabaseInsertRowDialog from "@/components/database/DatabaseInsertRowDialog.vue";
import FormSelect from "@/components/common/FormSelect.vue";
import { Button } from "@/components/ui/button";
import { copyText } from "@/lib/clipboard";
import { buildDelete, buildInsert, buildSelect, buildUpdate } from "@/lib/db-sql";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import type { DbCell, DbQueryResult, DbTableMeta } from "@/types/database";

const props = defineProps<{
  sessionId: string;
  database?: string;
  table: string;
  connected: boolean;
  engine: string;
}>();

const { t } = useI18n();
const pageSize = ref("100");
const offset = ref(0);
const result = ref<DbQueryResult | null>(null);
const meta = ref<DbTableMeta | null>(null);
const loading = ref(false);
const error = ref<string | null>(null);
const selectedRow = ref<number | null>(null);
const insertOpen = ref(false);
const menu = ref<{
  x: number;
  y: number;
  rowIndex: number;
  columnIndex: number;
} | null>(null);

const limit = computed(() => Math.min(1000, Math.max(1, Number(pageSize.value) || 100)));
const total = computed(() => {
  if (result.value?.totalRows !== undefined) return result.value.totalRows;
  if (!result.value) return 0;
  return offset.value + result.value.rows.length + (result.value.truncated ? 1 : 0);
});
const totalPages = computed(() =>
  total.value > 0 ? Math.max(1, Math.ceil(total.value / limit.value)) : null,
);
const page = computed(() => Math.floor(offset.value / limit.value) + 1);
const canPrev = computed(() => offset.value > 0);
const canNext = computed(() => {
  if (result.value?.totalRows !== undefined) {
    return offset.value + limit.value < result.value.totalRows;
  }
  return Boolean(result.value?.truncated) || result.value?.rows.length === limit.value;
});
const editable = computed(() => Boolean(meta.value && meta.value.primaryKeys.length > 0));
const primaryKeys = computed(() => meta.value?.primaryKeys ?? []);
const columns = computed(() => result.value?.columns.map((column) => column.name) ?? []);

const pageSizeOptions = [
  { value: "50", label: "50" },
  { value: "100", label: "100" },
  { value: "250", label: "250" },
  { value: "500", label: "500" },
  { value: "1000", label: "1000" },
];

async function load(): Promise<void> {
  if (!props.connected) {
    result.value = null;
    return;
  }
  loading.value = true;
  error.value = null;
  try {
    result.value = await ipc.toolDbTableData({
      sessionId: props.sessionId,
      database: props.database,
      table: props.table,
      limit: limit.value,
      offset: offset.value,
    });
    if (selectedRow.value !== null && selectedRow.value >= result.value.rows.length) {
      selectedRow.value = null;
    }
  } catch (cause: unknown) {
    error.value = toolErrorText(t, cause);
    result.value = null;
  } finally {
    loading.value = false;
  }
}

async function loadMeta(): Promise<void> {
  if (!props.connected) {
    meta.value = null;
    return;
  }
  try {
    meta.value = await ipc.toolDbTableMeta(props.sessionId, props.database, props.table);
  } catch {
    meta.value = null;
  }
}

function refresh(): void {
  void load();
  void loadMeta();
}

function goToOffset(next: number): void {
  const clamped = Math.max(0, next);
  if (clamped === offset.value) return;
  offset.value = clamped;
  void load();
}

function first(): void {
  goToOffset(0);
}

function previous(): void {
  if (!canPrev.value) return;
  goToOffset(Math.max(0, offset.value - limit.value));
}

function next(): void {
  if (!canNext.value) return;
  goToOffset(offset.value + limit.value);
}

function last(): void {
  if (total.value <= 0) return;
  goToOffset(Math.floor((total.value - 1) / limit.value) * limit.value);
}

function changePageSize(): void {
  offset.value = 0;
  void load();
}

function rowAt(rowIndex: number): DbCell[] | null {
  return result.value?.rows[rowIndex] ?? null;
}

function primaryKeyValues(row: DbCell[]): Array<{ column: string; value: string | null }> {
  return primaryKeys.value.map((key) => {
    const index = columns.value.indexOf(key);
    return {
      column: key,
      value: index >= 0 ? (row[index]?.text ?? null) : null,
    };
  });
}

async function commitEdit(payload: {
  rowIndex: number;
  column: string;
  value: string | null;
  row: DbCell[];
}): Promise<void> {
  try {
    await ipc.toolDbUpdateRow({
      sessionId: props.sessionId,
      database: props.database,
      table: props.table,
      primaryKeys: primaryKeyValues(payload.row),
      changes: [{ column: payload.column, value: payload.value }],
    });
    toast.success(t("database.updateSuccess"));
    await load();
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  }
}

async function setNull(rowIndex: number, columnIndex: number): Promise<void> {
  const row = rowAt(rowIndex);
  const column = columns.value[columnIndex];
  if (!row || !column) return;
  await commitEdit({ rowIndex, column, value: null, row });
  menu.value = null;
}

function openInsert(): void {
  if (!meta.value) {
    toast.info(t("database.noColumns"));
    return;
  }
  insertOpen.value = true;
}

function insertFromMenu(): void {
  menu.value = null;
  openInsert();
}

async function onInserted(): Promise<void> {
  selectedRow.value = null;
  await load();
}

async function deleteRowAt(rowIndex: number): Promise<void> {
  menu.value = null;
  const row = rowAt(rowIndex);
  if (!row) return;
  if (!editable.value) {
    toast.info(t("database.noPrimaryKey"));
    return;
  }
  if (!window.confirm(t("database.deleteRowConfirm"))) return;
  try {
    const outcome = await ipc.toolDbDeleteRow({
      sessionId: props.sessionId,
      database: props.database,
      table: props.table,
      primaryKeys: primaryKeyValues(row),
    });
    toast.success(t("database.deleteRowSuccess", { count: outcome.rowsAffected }));
    if (selectedRow.value === rowIndex) selectedRow.value = null;
    await load();
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  }
}

async function deleteSelected(): Promise<void> {
  if (selectedRow.value === null) {
    toast.info(t("database.selectRowFirst"));
    return;
  }
  await deleteRowAt(selectedRow.value);
}

function selectRow(rowIndex: number): void {
  selectedRow.value = rowIndex;
}

async function copySql(kind: "insert" | "update" | "delete" | "select" | "cell"): Promise<void> {
  const current = menu.value;
  const row = current ? rowAt(current.rowIndex) : null;
  if (!current || !row) return;
  const engine = props.engine;
  const database = props.database;
  const table = props.table;
  let sql: string | null = null;
  if (kind === "cell") {
    sql = row[current.columnIndex]?.text ?? "NULL";
  } else if (kind === "insert") {
    sql = buildInsert(engine, database, table, columns.value, row);
  } else if (kind === "update") {
    sql = buildUpdate(engine, database, table, columns.value, row, primaryKeys.value);
  } else if (kind === "delete") {
    sql = buildDelete(engine, database, table, columns.value, row, primaryKeys.value);
  } else if (kind === "select") {
    sql = buildSelect(engine, database, table, columns.value, row, primaryKeys.value);
  }
  if (!sql) {
    toast.info(t("database.noPrimaryKey"));
    menu.value = null;
    return;
  }
  if (await copyText(sql)) {
    toast.success(t("common.copiedShort"));
  } else {
    toast.error(t("tools.copyFailed"));
  }
  menu.value = null;
}

function onContextMenu(payload: {
  event: MouseEvent;
  rowIndex: number;
  columnIndex: number;
}): void {
  selectedRow.value = payload.rowIndex;
  const x = Math.min(payload.event.clientX, window.innerWidth - 230);
  const y = Math.min(payload.event.clientY, window.innerHeight - 300);
  menu.value = {
    x,
    y,
    rowIndex: payload.rowIndex,
    columnIndex: payload.columnIndex,
  };
}

function closeMenu(): void {
  menu.value = null;
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === "Escape") closeMenu();
}

watch(
  () => [props.sessionId, props.database, props.table, props.connected],
  () => {
    offset.value = 0;
    void load();
    void loadMeta();
  },
  { immediate: true },
);

onMounted(() => {
  window.addEventListener("click", closeMenu);
  window.addEventListener("keydown", onKeydown);
});

onBeforeUnmount(() => {
  window.removeEventListener("click", closeMenu);
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-2">
    <div
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline bg-well-soft px-2.5 py-1.5"
    >
      <span class="flex items-center gap-1.5 text-[11px] font-medium">
        <Table2 class="size-3.5 text-rx" />
        {{ table }}
      </span>
      <span v-if="database" class="numeric text-[10px] text-muted-foreground">
        {{ database }}
      </span>
      <span v-if="result" class="numeric text-[10px] text-muted-foreground">
        {{ t("database.elapsed", { ms: result.elapsedMs }) }}
      </span>
      <span v-if="meta" class="text-[10px] text-muted-foreground">
        {{ t("database.columnsCount", { count: meta.columns.length }) }}
        <span v-if="primaryKeys.length" class="ml-1 text-warn">
          PK: {{ primaryKeys.join(", ") }}
        </span>
      </span>
      <span v-if="editable" class="ml-auto text-[9.5px] text-signal">
        {{ t("database.doubleClickEdit") }}
      </span>
      <span v-else class="ml-auto text-[9.5px] text-muted-foreground">
        {{ t("database.readOnlyTable") }}
      </span>
      <Button
        variant="outline"
        size="sm"
        class="h-6 gap-1 border-hairline-strong bg-transparent px-1.5 text-[10px]"
        :disabled="!meta || loading"
        :title="t('database.newRow')"
        @click="openInsert"
      >
        <Plus class="size-2.5" />
        {{ t("database.newRow") }}
      </Button>
      <Button
        variant="ghost"
        size="sm"
        class="h-6 gap-1 px-1.5 text-[10px] text-muted-foreground"
        :disabled="selectedRow === null || !editable || loading"
        :title="primaryKeys.length ? t('database.deleteRow') : t('database.noPrimaryKey')"
        @click="deleteSelected"
      >
        <Trash2 class="size-2.5" />
        {{ t("database.deleteRow") }}
      </Button>
      <Button
        variant="ghost"
        size="icon-xs"
        class="size-7 text-muted-foreground"
        :disabled="loading"
        :title="t('database.refresh')"
        @click="refresh"
      >
        <RefreshCw class="size-3" :class="{ 'animate-spin': loading }" />
      </Button>
    </div>

    <p
      v-if="error"
      class="rounded-lg border border-error/25 bg-error/10 px-3 py-1.5 text-[10.5px] text-error"
    >
      {{ error }}
    </p>

    <DatabaseGrid
      :result="result"
      :loading="loading"
      :empty-label="t('database.emptyTable')"
      :editable="editable"
      :primary-keys="primaryKeys"
      :show-truncated="false"
      :selected-row="selectedRow"
      @edit="commitEdit"
      @contextmenu="onContextMenu"
      @select="selectRow"
    />

    <div
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline bg-well-soft px-2.5 py-1.5 text-[10px] text-muted-foreground"
    >
      <span class="numeric">
        {{ t("database.pageInfo", { page, pages: totalPages ?? 1, total }) }}
      </span>
      <div class="ml-auto flex items-center gap-1">
        <div class="w-[72px]">
          <FormSelect
            v-model="pageSize"
            :options="pageSizeOptions"
            @update:model-value="changePageSize"
          />
        </div>
        <Button
          variant="ghost"
          size="icon-xs"
          class="size-7 text-muted-foreground"
          :disabled="!canPrev || loading"
          :title="t('database.first')"
          @click="first"
        >
          <ChevronsLeft class="size-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          class="size-7 text-muted-foreground"
          :disabled="!canPrev || loading"
          :title="t('database.previous')"
          @click="previous"
        >
          <ChevronLeft class="size-3.5" />
        </Button>
        <span class="numeric min-w-[64px] text-center"> {{ page }} / {{ totalPages ?? 1 }} </span>
        <Button
          variant="ghost"
          size="icon-xs"
          class="size-7 text-muted-foreground"
          :disabled="!canNext || loading"
          :title="t('database.next')"
          @click="next"
        >
          <ChevronRight class="size-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          class="size-7 text-muted-foreground"
          :disabled="!canNext || loading"
          :title="t('database.last')"
          @click="last"
        >
          <ChevronsRight class="size-3.5" />
        </Button>
      </div>
    </div>

    <div
      v-if="menu"
      class="fixed z-50 w-[218px] overflow-hidden rounded-lg border border-hairline-strong bg-[color:var(--glass-strong)] py-1 text-[11px] shadow-2xl shadow-black/40 backdrop-blur-xl"
      :style="{ left: `${menu.x}px`, top: `${menu.y}px` }"
      @click.stop
    >
      <button
        type="button"
        class="block w-full px-3 py-1.5 text-left text-[11px] text-foreground hover:bg-overlay-1 disabled:cursor-not-allowed disabled:opacity-40"
        @click="copySql('select')"
      >
        {{ t("database.context.select") }}
      </button>
      <button
        type="button"
        class="block w-full px-3 py-1.5 text-left text-[11px] text-foreground hover:bg-overlay-1 disabled:cursor-not-allowed disabled:opacity-40"
        @click="copySql('insert')"
      >
        {{ t("database.context.insert") }}
      </button>
      <button
        type="button"
        class="block w-full px-3 py-1.5 text-left text-[11px] text-foreground hover:bg-overlay-1 disabled:cursor-not-allowed disabled:opacity-40"
        :disabled="!primaryKeys.length"
        @click="copySql('update')"
      >
        {{ t("database.context.update") }}
      </button>
      <button
        type="button"
        class="block w-full px-3 py-1.5 text-left text-[11px] text-foreground hover:bg-overlay-1 disabled:cursor-not-allowed disabled:opacity-40"
        :disabled="!primaryKeys.length"
        @click="copySql('delete')"
      >
        {{ t("database.context.delete") }}
      </button>
      <div class="my-1 h-px bg-hairline" />
      <button
        type="button"
        class="block w-full px-3 py-1.5 text-left text-[11px] text-foreground hover:bg-overlay-1 disabled:cursor-not-allowed disabled:opacity-40"
        @click="copySql('cell')"
      >
        {{ t("database.context.copyCell") }}
      </button>
      <button
        v-if="editable"
        type="button"
        class="block w-full px-3 py-1.5 text-left text-[11px] text-foreground hover:bg-overlay-1 disabled:cursor-not-allowed disabled:opacity-40"
        @click="setNull(menu.rowIndex, menu.columnIndex)"
      >
        {{ t("database.context.setNull") }}
      </button>
      <div class="my-1 h-px bg-hairline" />
      <button
        type="button"
        class="block w-full px-3 py-1.5 text-left text-[11px] text-foreground hover:bg-overlay-1 disabled:cursor-not-allowed disabled:opacity-40"
        :disabled="!meta"
        @click="insertFromMenu"
      >
        {{ t("database.context.addRow") }}
      </button>
      <button
        type="button"
        class="block w-full px-3 py-1.5 text-left text-[11px] text-error hover:bg-overlay-1 disabled:cursor-not-allowed disabled:opacity-40"
        :disabled="!editable"
        @click="deleteRowAt(menu.rowIndex)"
      >
        {{ t("database.context.deleteRow") }}
      </button>
    </div>

    <DatabaseInsertRowDialog
      v-model:open="insertOpen"
      :session-id="sessionId"
      :database="database"
      :table="table"
      :meta="meta"
      @inserted="onInserted"
    />
  </div>
</template>
