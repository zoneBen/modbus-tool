<script setup lang="ts">
import { Eraser, History, Play, WandSparkles } from "@lucide/vue";
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import DatabaseGrid from "@/components/database/DatabaseGrid.vue";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { formatSql } from "@/lib/sql-format";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import type { DbQueryResult } from "@/types/database";

const props = defineProps<{
  sessionId: string;
  database?: string;
  connected: boolean;
  initialSql?: string;
}>();

const { t } = useI18n();
const sql = ref(props.initialSql ?? "SELECT 1 AS ok;");
const maxRows = ref("500");
const running = ref(false);
const error = ref<string | null>(null);
const result = ref<DbQueryResult | null>(null);
const history = ref<string[]>([]);
const showHistory = ref(false);

const canRun = computed(() => props.connected && !running.value && sql.value.trim().length > 0);

async function run(): Promise<void> {
  if (!canRun.value) return;
  const statement = sql.value.trim();
  running.value = true;
  error.value = null;
  try {
    result.value = await ipc.toolDbQuery({
      sessionId: props.sessionId,
      database: props.database,
      sql: statement,
      maxRows: Math.min(5000, Math.max(1, Number(maxRows.value) || 500)),
      timeoutMs: 60_000,
    });
    history.value = [statement, ...history.value.filter((item) => item !== statement)].slice(0, 12);
  } catch (cause: unknown) {
    result.value = null;
    error.value = toolErrorText(t, cause);
  } finally {
    running.value = false;
  }
}

function format(): void {
  try {
    sql.value = formatSql(sql.value, 2);
  } catch {
    // Keep the original statement when it cannot be formatted.
  }
}

function recall(statement: string): void {
  sql.value = statement;
  showHistory.value = false;
}

function onKeydown(event: KeyboardEvent): void {
  if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
    event.preventDefault();
    void run();
  }
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-2">
    <div class="space-y-2 rounded-xl border border-hairline bg-well-soft p-2.5">
      <div class="flex flex-wrap items-center gap-2">
        <span class="text-[10.5px] text-muted-foreground">
          {{ database ? `${t("database.database")}: ${database}` : t("database.noDatabase") }}
        </span>
        <div class="ml-auto flex items-center gap-1.5">
          <Input
            v-model="maxRows"
            class="numeric h-7 w-20 rounded-md border-hairline-strong bg-well text-[10.5px]"
            :title="t('database.maxRows')"
          />
          <Button
            variant="ghost"
            size="sm"
            class="h-7 gap-1 px-1.5 text-[10.5px] text-muted-foreground"
            :title="t('database.format')"
            @click="format"
          >
            <WandSparkles class="size-3" />
            {{ t("database.format") }}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            class="h-7 gap-1 px-1.5 text-[10.5px] text-muted-foreground"
            :disabled="!history.length"
            @click="showHistory = !showHistory"
          >
            <History class="size-3" />
            {{ t("database.history") }}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            class="h-7 gap-1 px-1.5 text-[10.5px] text-muted-foreground"
            @click="
              sql = '';
              result = null;
              error = null;
            "
          >
            <Eraser class="size-3" />
            {{ t("database.clear") }}
          </Button>
          <Button size="sm" class="h-7 gap-1 text-[10.5px]" :disabled="!canRun" @click="run">
            <Play class="size-3" />
            {{ running ? t("database.running") : t("database.run") }}
          </Button>
        </div>
      </div>

      <div
        v-if="showHistory"
        class="flex flex-wrap gap-1 rounded-lg border border-hairline bg-well p-1.5"
      >
        <button
          v-for="(item, index) in history"
          :key="index"
          type="button"
          class="max-w-[320px] truncate rounded border border-hairline px-1.5 py-0.5 text-left text-[9.5px] text-muted-foreground hover:border-signal/30 hover:text-signal"
          :title="item"
          @click="recall(item)"
        >
          {{ item.replace(/\s+/g, " ") }}
        </button>
      </div>

      <textarea
        v-model="sql"
        spellcheck="false"
        class="scrollbar-thin numeric h-[150px] w-full resize-y rounded-lg border border-hairline bg-well px-3 py-2 text-[11.5px] leading-relaxed text-foreground caret-signal outline-none placeholder:text-muted-foreground/50 focus:border-signal/50"
        :placeholder="t('database.sqlPlaceholder')"
        @keydown="onKeydown"
      />
    </div>

    <p
      v-if="error"
      class="rounded-lg border border-error/25 bg-error/10 px-3 py-1.5 text-[10.5px] text-error"
    >
      {{ error }}
    </p>

    <DatabaseGrid :result="result" :loading="running" />
  </div>
</template>
