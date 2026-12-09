<script setup lang="ts">
import { ChevronLeft, ChevronRight, RefreshCw, Table2 } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import DatabaseGrid from "@/components/database/DatabaseGrid.vue";
import { Button } from "@/components/ui/button";
import FormSelect from "@/components/common/FormSelect.vue";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import type { DbQueryResult } from "@/types/database";

const props = defineProps<{
  sessionId: string;
  database?: string;
  table: string;
  connected: boolean;
}>();

const { t } = useI18n();
const pageSize = ref("100");
const offset = ref(0);
const result = ref<DbQueryResult | null>(null);
const loading = ref(false);
const error = ref<string | null>(null);

const limit = computed(() => Math.min(1000, Math.max(1, Number(pageSize.value) || 100)));
const page = computed(() => Math.floor(offset.value / limit.value) + 1);
const canPrev = computed(() => offset.value > 0);
const canNext = computed(() => Boolean(result.value?.truncated));

const pageSizeOptions = [
  { value: "50", label: "50" },
  { value: "100", label: "100" },
  { value: "250", label: "250" },
  { value: "500", label: "500" },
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
  } catch (cause: unknown) {
    error.value = toolErrorText(t, cause);
    result.value = null;
  } finally {
    loading.value = false;
  }
}

function refresh(): void {
  void load();
}

function previous(): void {
  if (!canPrev.value) return;
  offset.value = Math.max(0, offset.value - limit.value);
  void load();
}

function next(): void {
  if (!canNext.value) return;
  offset.value += limit.value;
  void load();
}

function changePageSize(): void {
  offset.value = 0;
  void load();
}

watch(
  () => [props.sessionId, props.database, props.table, props.connected],
  () => {
    offset.value = 0;
    void load();
  },
  { immediate: true },
);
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
      <div class="ml-auto flex items-center gap-1">
        <div class="w-[74px]">
          <FormSelect
            v-model="pageSize"
            :options="pageSizeOptions"
            @update:model-value="changePageSize"
          />
        </div>
        <Button
          variant="ghost"
          size="sm"
          class="h-7 gap-1 px-1.5 text-[10.5px] text-muted-foreground"
          :disabled="!canPrev || loading"
          @click="previous"
        >
          <ChevronLeft class="size-3" />
          {{ t("database.previous") }}
        </Button>
        <span class="numeric w-8 text-center text-[10px] text-muted-foreground">{{ page }}</span>
        <Button
          variant="ghost"
          size="sm"
          class="h-7 gap-1 px-1.5 text-[10.5px] text-muted-foreground"
          :disabled="!canNext || loading"
          @click="next"
        >
          {{ t("database.next") }}
          <ChevronRight class="size-3" />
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
    </div>

    <p
      v-if="error"
      class="rounded-lg border border-error/25 bg-error/10 px-3 py-1.5 text-[10.5px] text-error"
    >
      {{ error }}
    </p>

    <DatabaseGrid :result="result" :loading="loading" :empty-label="t('database.emptyTable')" />
  </div>
</template>
