<script setup lang="ts">
import { Download, FileCode2 } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import type { DbTable } from "@/types/database";

const open = defineModel<boolean>("open", { default: false });
const props = defineProps<{
  sessionId: string | null;
  database: string | null;
}>();
const emit = defineEmits<{ (event: "exported"): void }>();

const { t } = useI18n();
const tables = ref<DbTable[]>([]);
const selected = ref<Set<string>>(new Set());
const includeSchema = ref(true);
const includeData = ref(true);
const filePath = ref("");
const loading = ref(false);
const error = ref<string | null>(null);

const allSelected = computed(
  () => tables.value.length > 0 && selected.value.size === tables.value.length,
);

async function load(): Promise<void> {
  if (!open.value || !props.sessionId || !props.database) return;
  error.value = null;
  try {
    tables.value = (await ipc.toolDbTables(props.sessionId, props.database)).filter(
      (table) => table.kind === "table",
    );
    selected.value = new Set(tables.value.map((table) => table.name));
    if (!filePath.value) {
      const stamp = new Date().toISOString().slice(0, 10);
      filePath.value = `${props.database}-${stamp}.sql`;
    }
  } catch (cause: unknown) {
    error.value = toolErrorText(t, cause);
    tables.value = [];
  }
}

function toggle(name: string): void {
  const next = new Set(selected.value);
  if (next.has(name)) next.delete(name);
  else next.add(name);
  selected.value = next;
}

function toggleAll(): void {
  selected.value = allSelected.value ? new Set() : new Set(tables.value.map((table) => table.name));
}

async function browse(): Promise<void> {
  const path = await ipc.pickSavePath(filePath.value || `${props.database ?? "export"}.sql`);
  if (path) filePath.value = path;
}

async function run(): Promise<void> {
  if (!props.sessionId || !filePath.value.trim()) {
    error.value = t("database.exportNoTables");
    return;
  }
  if (!selected.value.size) {
    error.value = t("database.exportNoTables");
    return;
  }
  if (!includeSchema.value && !includeData.value) {
    error.value = t("database.exportNoTables");
    return;
  }
  loading.value = true;
  error.value = null;
  try {
    const result = await ipc.toolDbExportSql({
      sessionId: props.sessionId,
      database: props.database ?? undefined,
      tables: Array.from(selected.value),
      includeSchema: includeSchema.value,
      includeData: includeData.value,
      filePath: filePath.value.trim(),
    });
    toast.success(
      t("database.exportSuccess", {
        tables: result.tables.length,
        rows: result.rows,
      }),
      { description: result.filePath },
    );
    emit("exported");
    open.value = false;
  } catch (cause: unknown) {
    error.value = toolErrorText(t, cause);
  } finally {
    loading.value = false;
  }
}

watch(open, () => void load());
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="flex max-h-[85vh] flex-col gap-0 overflow-hidden border-hairline-strong bg-[color:var(--glass-strong)] p-0 shadow-2xl shadow-black/30 backdrop-blur-2xl sm:max-w-[620px]"
    >
      <DialogHeader class="border-b border-hairline px-5 py-4">
        <DialogTitle class="flex items-center gap-2 text-[13.5px]">
          <span
            class="flex size-7 items-center justify-center rounded-lg border border-signal/25 bg-signal/10 text-signal"
          >
            <FileCode2 class="size-3.5" />
          </span>
          {{ t("database.exportTitle") }}
        </DialogTitle>
        <DialogDescription class="text-[11.5px] text-muted-foreground">
          {{ t("database.exportHint") }}
        </DialogDescription>
      </DialogHeader>

      <div class="scrollbar-thin min-h-0 flex-1 space-y-3 overflow-y-auto px-5 py-4">
        <div class="space-y-1.5">
          <Label class="text-[11px] text-muted-foreground">{{ t("database.sqlFile") }}</Label>
          <div class="flex gap-1.5">
            <Input
              v-model="filePath"
              class="numeric h-9 min-w-0 flex-1 rounded-lg border-hairline-strong bg-well text-[12px]"
            />
            <Button
              variant="outline"
              size="sm"
              class="h-9 shrink-0 gap-1 border-hairline-strong bg-transparent text-[11px]"
              @click="browse"
            >
              <Download class="size-3.5" />
              {{ t("database.save") }}
            </Button>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-4">
          <label class="flex items-center gap-2 text-[11px]">
            <Switch v-model="includeSchema" />
            {{ t("database.exportSchema") }}
          </label>
          <label class="flex items-center gap-2 text-[11px]">
            <Switch v-model="includeData" />
            {{ t("database.exportData") }}
          </label>
          <button
            type="button"
            class="ml-auto text-[10.5px] text-muted-foreground hover:text-foreground"
            @click="toggleAll"
          >
            {{ allSelected ? t("database.exportNone") : t("database.exportSelectAll") }}
          </button>
        </div>

        <div class="space-y-1.5">
          <Label class="text-[11px] text-muted-foreground">{{ t("database.exportTables") }}</Label>
          <div
            class="scrollbar-thin max-h-[260px] space-y-0.5 overflow-y-auto rounded-lg border border-hairline bg-well-soft p-2"
          >
            <label
              v-for="table in tables"
              :key="table.name"
              class="flex items-center gap-2 rounded px-1.5 py-1 text-[11px] hover:bg-overlay-1"
            >
              <input
                type="checkbox"
                :checked="selected.has(table.name)"
                class="size-3.5 accent-signal"
                @change="toggle(table.name)"
              />
              <span class="min-w-0 flex-1 truncate">{{ table.name }}</span>
              <span class="text-[9px] text-muted-foreground">{{ table.kind }}</span>
            </label>
            <p
              v-if="!tables.length"
              class="px-2 py-4 text-center text-[10.5px] text-muted-foreground"
            >
              {{ t("database.noTables") }}
            </p>
          </div>
        </div>

        <p
          v-if="error"
          class="rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
        >
          {{ error }}
        </p>
      </div>

      <DialogFooter class="border-t border-hairline bg-well-soft px-5 py-3">
        <Button variant="ghost" size="sm" class="h-8 text-[12px]" @click="open = false">
          {{ t("common.cancel") }}
        </Button>
        <Button size="sm" class="h-8 gap-1 text-[12px]" :disabled="loading" @click="run">
          <Download class="size-3.5" />
          {{ loading ? t("tools.running") : t("database.exportButton") }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>
