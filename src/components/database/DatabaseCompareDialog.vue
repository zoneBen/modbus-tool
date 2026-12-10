<script setup lang="ts">
import { ArrowLeftRight, Database, GitCompare } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import type { Ref } from "vue";
import { useI18n } from "vue-i18n";
import FormSelect from "@/components/common/FormSelect.vue";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import { useDatabaseStore } from "@/stores/database";
import type {
  DbCompareSummary,
  DbDataCompareResult,
  DbDataRowDiff,
  DbDatabase,
  DbStructureCompareResult,
  DbStructureTableDiff,
  DbTable,
} from "@/types/database";

const open = defineModel<boolean>("open", { default: false });
const { t } = useI18n();
const db = useDatabaseStore();

const sourceProfileId = ref<string | null>(null);
const targetProfileId = ref<string | null>(null);
const sourceDatabase = ref<string | null>(null);
const targetDatabase = ref<string | null>(null);
const sourceTable = ref<string | null>(null);
const targetTable = ref<string | null>(null);
const mode = ref<"structure" | "data">("structure");
const sourceDatabases = ref<DbDatabase[]>([]);
const targetDatabases = ref<DbDatabase[]>([]);
const sourceTables = ref<DbTable[]>([]);
const targetTables = ref<DbTable[]>([]);
const loading = ref(false);
const error = ref<string | null>(null);
const structure = ref<DbStructureCompareResult | null>(null);
const dataResult = ref<DbDataCompareResult | null>(null);
const expandedTable = ref<string | null>(null);
const expandedRow = ref<string | null>(null);

function nullableModel(source: Ref<string | null>) {
  return computed<string>({
    get: () => source.value ?? "",
    set: (value) => {
      source.value = value || null;
    },
  });
}

const sourceProfileModel = nullableModel(sourceProfileId);
const targetProfileModel = nullableModel(targetProfileId);
const sourceDatabaseModel = nullableModel(sourceDatabase);
const targetDatabaseModel = nullableModel(targetDatabase);
const sourceTableModel = nullableModel(sourceTable);
const targetTableModel = nullableModel(targetTable);

const connectedProfiles = computed(() =>
  db.profiles.filter(
    (profile) => db.statuses[profile.id] === "connected" && Boolean(db.sessionIds[profile.id]),
  ),
);
const sourceSession = computed(() =>
  sourceProfileId.value ? (db.sessionIds[sourceProfileId.value] ?? null) : null,
);
const targetSession = computed(() =>
  targetProfileId.value ? (db.sessionIds[targetProfileId.value] ?? null) : null,
);
const profileOptions = computed(() =>
  connectedProfiles.value.map((profile) => ({
    value: profile.id,
    label: `${profile.name} (${profile.engine.toUpperCase()})`,
  })),
);
const databaseOptions = (databases: DbDatabase[]) =>
  databases.map((database) => ({ value: database.name, label: database.name }));
const tableOptions = (tables: DbTable[]) =>
  tables.map((table) => ({
    value: table.name,
    label: `${table.name}${table.kind === "view" ? " (view)" : ""}`,
  }));
const modeOptions = computed(() => [
  { value: "structure" as const, label: t("database.structure") },
  { value: "data" as const, label: t("database.data") },
]);
const summary = computed<DbCompareSummary | null>(() =>
  mode.value === "structure"
    ? (structure.value?.summary ?? null)
    : (dataResult.value?.summary ?? null),
);

async function loadDatabases(profileId: string | null, target: "source" | "target"): Promise<void> {
  const sessionId = profileId ? db.sessionIds[profileId] : null;
  if (!sessionId) return;
  try {
    const databases = await ipc.toolDbDatabases(sessionId);
    if (target === "source") {
      sourceDatabases.value = databases;
      if (!sourceDatabase.value || !databases.some((item) => item.name === sourceDatabase.value)) {
        sourceDatabase.value = databases[0]?.name ?? null;
      }
    } else {
      targetDatabases.value = databases;
      if (!targetDatabase.value || !databases.some((item) => item.name === targetDatabase.value)) {
        targetDatabase.value = databases[0]?.name ?? null;
      }
    }
  } catch {
    if (target === "source") sourceDatabases.value = [];
    else targetDatabases.value = [];
  }
}

async function loadTables(
  sessionId: string | null,
  database: string | null,
  target: "source" | "target",
): Promise<void> {
  if (!sessionId || !database) return;
  try {
    const tables = await ipc.toolDbTables(sessionId, database);
    if (target === "source") {
      sourceTables.value = tables;
      if (!sourceTable.value || !tables.some((item) => item.name === sourceTable.value)) {
        sourceTable.value = tables[0]?.name ?? null;
      }
    } else {
      targetTables.value = tables;
      if (!targetTable.value || !tables.some((item) => item.name === targetTable.value)) {
        targetTable.value = tables[0]?.name ?? null;
      }
    }
  } catch {
    if (target === "source") sourceTables.value = [];
    else targetTables.value = [];
  }
}

async function resetAndLoad(): Promise<void> {
  if (!open.value) return;
  structure.value = null;
  dataResult.value = null;
  error.value = null;
  expandedTable.value = null;
  expandedRow.value = null;
  if (!connectedProfiles.value.length) return;
  if (!sourceProfileId.value) sourceProfileId.value = db.activeId ?? connectedProfiles.value[0].id;
  if (!targetProfileId.value) {
    targetProfileId.value =
      connectedProfiles.value.find((profile) => profile.id !== sourceProfileId.value)?.id ??
      sourceProfileId.value;
  }
  await loadDatabases(sourceProfileId.value, "source");
  await loadDatabases(targetProfileId.value, "target");
  if (mode.value === "data") {
    await loadTables(sourceSession.value, sourceDatabase.value, "source");
    await loadTables(targetSession.value, targetDatabase.value, "target");
  }
}

async function compare(): Promise<void> {
  if (!sourceSession.value || !targetSession.value) {
    error.value = t("database.compareNeedConnections");
    return;
  }
  loading.value = true;
  error.value = null;
  structure.value = null;
  dataResult.value = null;
  try {
    if (mode.value === "structure") {
      structure.value = await ipc.toolDbCompareStructure({
        sourceSessionId: sourceSession.value,
        sourceDatabase: sourceDatabase.value ?? undefined,
        targetSessionId: targetSession.value,
        targetDatabase: targetDatabase.value ?? undefined,
      });
    } else {
      if (!sourceTable.value || !targetTable.value) {
        error.value = t("database.compareNeedTables");
        return;
      }
      dataResult.value = await ipc.toolDbCompareData({
        sourceSessionId: sourceSession.value,
        sourceDatabase: sourceDatabase.value ?? undefined,
        sourceTable: sourceTable.value,
        targetSessionId: targetSession.value,
        targetDatabase: targetDatabase.value ?? undefined,
        targetTable: targetTable.value,
        limit: 5000,
      });
    }
  } catch (cause: unknown) {
    error.value = toolErrorText(t, cause);
  } finally {
    loading.value = false;
  }
}

function statusTone(status: string): string {
  if (status === "same") return "border-signal/25 bg-signal/10 text-signal";
  if (status === "changed") return "border-warn/25 bg-warn/10 text-warn";
  if (status === "missingSource" || status === "added") return "border-rx/25 bg-rx/10 text-rx";
  return "border-error/25 bg-error/10 text-error";
}

function statusLabel(status: string): string {
  if (status === "same") return t("database.statusSame");
  if (status === "changed") return t("database.statusChanged");
  if (status === "missingSource") return t("database.statusMissingSource");
  if (status === "missingTarget") return t("database.statusMissingTarget");
  if (status === "added") return t("database.rowAdded");
  if (status === "removed") return t("database.rowRemoved");
  return status;
}

function tableColumns(diff: DbStructureTableDiff, side: "source" | "target"): string {
  const columns = side === "source" ? diff.source : diff.target;
  if (!columns) return "—";
  return columns.map((column) => `${column.name} ${column.dataType}`).join("\n");
}

function rowChangeLabel(row: DbDataRowDiff): string {
  return row.changes.map((change) => change.column).join(", ") || "—";
}

function cellText(value: { text: string | null } | undefined): string {
  if (!value || value.text === null) return "NULL";
  return value.text;
}

watch(open, () => void resetAndLoad());
watch(sourceProfileId, async (value) => {
  sourceDatabase.value = null;
  sourceTable.value = null;
  await loadDatabases(value, "source");
  if (mode.value === "data") await loadTables(sourceSession.value, sourceDatabase.value, "source");
});
watch(targetProfileId, async (value) => {
  targetDatabase.value = null;
  targetTable.value = null;
  await loadDatabases(value, "target");
  if (mode.value === "data") await loadTables(targetSession.value, targetDatabase.value, "target");
});
watch(sourceDatabase, async (value) => {
  sourceTable.value = null;
  if (mode.value === "data") await loadTables(sourceSession.value, value, "source");
});
watch(targetDatabase, async (value) => {
  targetTable.value = null;
  if (mode.value === "data") await loadTables(targetSession.value, value, "target");
});
watch(mode, async () => {
  if (mode.value === "data") {
    await loadTables(sourceSession.value, sourceDatabase.value, "source");
    await loadTables(targetSession.value, targetDatabase.value, "target");
  }
});
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="flex max-h-[92vh] flex-col gap-0 overflow-hidden border-hairline-strong bg-[color:var(--glass-strong)] p-0 shadow-2xl shadow-black/30 backdrop-blur-2xl sm:max-w-[1180px]"
    >
      <DialogHeader class="border-b border-hairline px-5 py-4">
        <DialogTitle class="flex items-center gap-2 text-[13.5px]">
          <span
            class="flex size-7 items-center justify-center rounded-lg border border-rx/25 bg-rx/10 text-rx"
          >
            <GitCompare class="size-3.5" />
          </span>
          {{ t("database.compareTitle") }}
        </DialogTitle>
        <DialogDescription class="text-[11.5px] text-muted-foreground">
          {{ t("database.compareHint") }}
        </DialogDescription>
      </DialogHeader>

      <div class="scrollbar-thin min-h-0 flex-1 overflow-y-auto p-4">
        <div
          v-if="!connectedProfiles.length"
          class="rounded-xl border border-warn/25 bg-warn/10 px-4 py-6 text-center text-[11px] text-warn"
        >
          {{ t("database.compareNeedConnections") }}
        </div>

        <template v-else>
          <div class="grid gap-3 lg:grid-cols-[1fr_auto_1fr]">
            <div class="space-y-2 rounded-xl border border-hairline bg-well-soft p-3">
              <p class="text-[10px] font-medium uppercase tracking-wider text-rx">
                {{ t("database.source") }}
              </p>
              <div class="space-y-1.5">
                <Label class="text-[10px] text-muted-foreground">{{
                  t("database.connection")
                }}</Label>
                <FormSelect v-model="sourceProfileModel" :options="profileOptions" />
              </div>
              <div class="space-y-1.5">
                <Label class="text-[10px] text-muted-foreground">{{
                  t("database.database")
                }}</Label>
                <FormSelect
                  v-model="sourceDatabaseModel"
                  :options="databaseOptions(sourceDatabases)"
                />
              </div>
              <div v-if="mode === 'data'" class="space-y-1.5">
                <Label class="text-[10px] text-muted-foreground">{{ t("database.table") }}</Label>
                <FormSelect v-model="sourceTableModel" :options="tableOptions(sourceTables)" />
              </div>
            </div>

            <div class="flex items-center justify-center">
              <span
                class="flex size-9 items-center justify-center rounded-full border border-hairline bg-well text-muted-foreground"
              >
                <ArrowLeftRight class="size-4" />
              </span>
            </div>

            <div class="space-y-2 rounded-xl border border-hairline bg-well-soft p-3">
              <p class="text-[10px] font-medium uppercase tracking-wider text-sim">
                {{ t("database.target") }}
              </p>
              <div class="space-y-1.5">
                <Label class="text-[10px] text-muted-foreground">{{
                  t("database.connection")
                }}</Label>
                <FormSelect v-model="targetProfileModel" :options="profileOptions" />
              </div>
              <div class="space-y-1.5">
                <Label class="text-[10px] text-muted-foreground">{{
                  t("database.database")
                }}</Label>
                <FormSelect
                  v-model="targetDatabaseModel"
                  :options="databaseOptions(targetDatabases)"
                />
              </div>
              <div v-if="mode === 'data'" class="space-y-1.5">
                <Label class="text-[10px] text-muted-foreground">{{ t("database.table") }}</Label>
                <FormSelect v-model="targetTableModel" :options="tableOptions(targetTables)" />
              </div>
            </div>
          </div>

          <div
            class="mt-3 flex flex-wrap items-end gap-2 rounded-xl border border-hairline bg-well-soft p-3"
          >
            <div class="space-y-1.5">
              <Label class="text-[10px] text-muted-foreground">{{ t("database.compare") }}</Label>
              <div class="w-[180px]">
                <FormSelect v-model="mode" :options="modeOptions" />
              </div>
            </div>
            <Button size="sm" class="h-8 gap-1.5 text-[11px]" :disabled="loading" @click="compare">
              <GitCompare class="size-3.5" />
              {{ loading ? t("database.comparing") : t("database.compareRun") }}
            </Button>
            <span v-if="summary" class="ml-auto flex flex-wrap gap-1.5 text-[10px]">
              <span class="rounded border border-signal/25 bg-signal/10 px-1.5 py-0.5 text-signal">
                {{ t("database.summarySame", { count: summary.same }) }}
              </span>
              <span class="rounded border border-warn/25 bg-warn/10 px-1.5 py-0.5 text-warn">
                {{ t("database.summaryChanged", { count: summary.changed }) }}
              </span>
              <span class="rounded border border-rx/25 bg-rx/10 px-1.5 py-0.5 text-rx">
                {{ t("database.summaryMissingSource", { count: summary.missingSource }) }}
              </span>
              <span class="rounded border border-error/25 bg-error/10 px-1.5 py-0.5 text-error">
                {{ t("database.summaryMissingTarget", { count: summary.missingTarget }) }}
              </span>
            </span>
          </div>

          <p
            v-if="error"
            class="mt-3 rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
          >
            {{ error }}
          </p>

          <div v-if="structure" class="mt-3 space-y-1.5">
            <div
              v-for="diff in structure.tables"
              :key="diff.table"
              class="rounded-lg border border-hairline bg-well-soft"
            >
              <button
                type="button"
                class="flex w-full items-center gap-2 px-3 py-2 text-left text-[11px]"
                @click="expandedTable = expandedTable === diff.table ? null : diff.table"
              >
                <Database class="size-3 text-muted-foreground" />
                <span class="min-w-0 flex-1 truncate font-medium">{{ diff.table }}</span>
                <span
                  class="rounded border px-1.5 py-0.5 text-[9px]"
                  :class="statusTone(diff.status)"
                >
                  {{ statusLabel(diff.status) }}
                </span>
                <span v-if="diff.changes.length" class="text-[9.5px] text-muted-foreground">
                  {{ diff.changes.length }}
                </span>
              </button>
              <div v-if="expandedTable === diff.table" class="border-t border-hairline px-3 py-2">
                <div v-if="diff.changes.length" class="mb-2 space-y-0.5">
                  <p class="text-[9px] uppercase tracking-wider text-muted-foreground">
                    {{ t("database.compareStructureDiff") }}
                  </p>
                  <p
                    v-for="change in diff.changes"
                    :key="change"
                    class="numeric text-[10px] text-warn"
                  >
                    {{ change }}
                  </p>
                </div>
                <div class="grid gap-3 lg:grid-cols-2">
                  <div>
                    <p class="mb-1 text-[9px] uppercase tracking-wider text-rx">
                      {{ t("database.source") }}
                    </p>
                    <pre
                      class="numeric max-h-[180px] overflow-auto whitespace-pre-wrap text-[10px] text-muted-foreground"
                      >{{ tableColumns(diff, "source") }}</pre>
                  </div>
                  <div>
                    <p class="mb-1 text-[9px] uppercase tracking-wider text-sim">
                      {{ t("database.target") }}
                    </p>
                    <pre
                      class="numeric max-h-[180px] overflow-auto whitespace-pre-wrap text-[10px] text-muted-foreground"
                      >{{ tableColumns(diff, "target") }}</pre>
                  </div>
                </div>
              </div>
            </div>
            <p
              v-if="!structure.tables.length"
              class="py-6 text-center text-[11px] text-muted-foreground"
            >
              {{ t("database.noDifferences") }}
            </p>
          </div>

          <div v-if="dataResult" class="mt-3 space-y-1.5">
            <p v-if="dataResult.truncated" class="text-[10px] text-warn">
              {{ t("database.compareTruncated") }}
            </p>
            <div
              v-for="row in dataResult.rows"
              :key="row.key"
              class="rounded-lg border border-hairline bg-well-soft"
            >
              <button
                type="button"
                class="flex w-full items-center gap-2 px-3 py-2 text-left text-[11px]"
                @click="expandedRow = expandedRow === row.key ? null : row.key"
              >
                <span class="numeric min-w-0 flex-1 truncate">{{ row.key }}</span>
                <span
                  class="rounded border px-1.5 py-0.5 text-[9px]"
                  :class="statusTone(row.status)"
                >
                  {{ statusLabel(row.status) }}
                </span>
                <span class="text-[9.5px] text-muted-foreground">{{ rowChangeLabel(row) }}</span>
              </button>
              <div v-if="expandedRow === row.key" class="border-t border-hairline px-3 py-2">
                <div v-if="row.changes.length" class="space-y-1">
                  <p class="text-[9px] uppercase tracking-wider text-muted-foreground">
                    {{ t("database.changes") }}
                  </p>
                  <div
                    v-for="change in row.changes"
                    :key="change.column"
                    class="grid gap-1 rounded-md bg-overlay-1 px-2 py-1 text-[10px] lg:grid-cols-[140px_1fr_1fr]"
                  >
                    <span class="text-warn">{{ change.column }}</span>
                    <span class="numeric truncate text-muted-foreground">
                      {{ t("database.source") }}: {{ cellText(change.source) }}
                    </span>
                    <span class="numeric truncate text-foreground">
                      {{ t("database.target") }}: {{ cellText(change.target) }}
                    </span>
                  </div>
                </div>
                <div v-else class="grid gap-3 lg:grid-cols-2">
                  <div>
                    <p class="mb-1 text-[9px] uppercase tracking-wider text-rx">
                      {{ t("database.source") }}
                    </p>
                    <p class="numeric break-all text-[10px] text-muted-foreground">
                      {{ row.source ? row.source.map(cellText).join(" | ") : "—" }}
                    </p>
                  </div>
                  <div>
                    <p class="mb-1 text-[9px] uppercase tracking-wider text-sim">
                      {{ t("database.target") }}
                    </p>
                    <p class="numeric break-all text-[10px] text-muted-foreground">
                      {{ row.target ? row.target.map(cellText).join(" | ") : "—" }}
                    </p>
                  </div>
                </div>
              </div>
            </div>
            <p v-if="!dataResult.rows.length" class="py-6 text-center text-[11px] text-signal">
              {{ t("database.noDifferences") }}
            </p>
          </div>

          <p
            v-if="!structure && !dataResult && !error"
            class="mt-3 rounded-xl border border-dashed border-hairline px-4 py-8 text-center text-[11px] text-muted-foreground"
          >
            {{ t("database.compareSelectHint") }}
          </p>
        </template>
      </div>
    </DialogContent>
  </Dialog>
</template>
