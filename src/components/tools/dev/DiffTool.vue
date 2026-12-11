<script setup lang="ts">
import {
  Check,
  Copy,
  FileDiff,
  FilePlus2,
  FolderOpen,
  Layers,
  PackageCheck,
  RefreshCw,
} from "@lucide/vue";
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { isTauri } from "@tauri-apps/api/core";
import { confirm } from "@tauri-apps/plugin-dialog";
import { toast } from "vue-sonner";
import ToolPanelFrame from "@/components/tools/ToolPanelFrame.vue";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useCopyFeedback } from "@/composables/useCopyFeedback";
import { diffLines, diffStats } from "@/lib/diff";
import { ipc } from "@/lib/ipc";
import { useToolboxStore } from "@/stores/toolbox";
import type { DiffCompareResult, DiffEntry } from "@/types/tools";
import { toToolError } from "@/types/tools";

type Mode = "text" | "file" | "folder";

const { t } = useI18n();
const toolbox = useToolboxStore();
const { copy, isCopied } = useCopyFeedback();

const mode = toolbox.toolPref<Mode>("dev.diff.mode", "text");
const left = toolbox.toolPref("dev.diff.left", "alpha\nbravo\ncharlie\ndelta");
const right = toolbox.toolPref("dev.diff.right", "alpha\nbravo\nCHARLIE\ndelta\necho");
const leftPath = toolbox.toolPref("dev.diff.leftPath", "");
const rightPath = toolbox.toolPref("dev.diff.rightPath", "");
const batchSize = toolbox.toolPref("dev.diff.batchSize", 80);
const result = ref<DiffCompareResult | null>(null);
const loading = ref(false);
const error = ref<string | null>(null);
const status = ref<string | null>(null);
const selected = ref<string | null>(null);

const textResult = computed(() => {
  try {
    const lines = diffLines(left.value, right.value);
    return { lines, stats: diffStats(lines), error: null };
  } catch (cause: unknown) {
    return {
      lines: [],
      stats: { added: 0, removed: 0, same: 0 },
      error: cause instanceof Error ? cause.message : String(cause),
    };
  }
});

const diffText = computed(() =>
  textResult.value.lines
    .filter((line) => line.kind !== "same")
    .map((line) => `${line.kind === "add" ? "+" : "-"} ${line.text}`)
    .join("\n"),
);

const tone: Record<string, string> = {
  add: "bg-signal/10 text-signal",
  remove: "bg-error/10 text-error",
  same: "text-muted-foreground",
};
const marker: Record<string, string> = { add: "+", remove: "-", same: " " };

const entries = computed(() => result.value?.entries ?? []);
const selectedEntry = computed<DiffEntry | null>(
  () => entries.value.find((entry) => entry.path === selected.value) ?? entries.value[0] ?? null,
);

const statusTone: Record<string, string> = {
  added: "text-signal",
  removed: "text-error",
  modified: "text-warn",
  same: "text-muted-foreground",
};

const previewLines = computed(() => {
  const unified = selectedEntry.value?.unified;
  if (!unified) return [];
  return unified.split("\n").map((line) => {
    if (line.startsWith("@@")) return { text: line, tone: "text-sky-400" };
    if (line.startsWith("+++") || line.startsWith("---")) {
      return { text: line, tone: "text-muted-foreground" };
    }
    if (line.startsWith("+")) return { text: line, tone: "bg-signal/10 text-signal" };
    if (line.startsWith("-")) return { text: line, tone: "bg-error/10 text-error" };
    return { text: line, tone: "text-muted-foreground" };
  });
});

function formatSize(bytes: number | null): string {
  if (bytes === null) return "—";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

async function pickSide(side: "left" | "right"): Promise<void> {
  if (mode.value === "folder") {
    const path = await ipc.pickDirectory();
    if (path) (side === "left" ? leftPath : rightPath).value = path;
  } else {
    const path = await ipc.pickFile([{ name: t("database.allFiles"), extensions: ["*"] }]);
    if (path) (side === "left" ? leftPath : rightPath).value = path;
  }
}

async function compare(offset = 0, append = false, limit = batchSize.value): Promise<void> {
  if (!leftPath.value.trim() || !rightPath.value.trim()) {
    error.value = t("devTools.diff.choosePaths");
    return;
  }
  loading.value = true;
  error.value = null;
  status.value = null;
  try {
    const next = await ipc.toolDiffCompare({
      left: leftPath.value.trim(),
      right: rightPath.value.trim(),
      limit,
      offset,
    });
    result.value =
      append && result.value
        ? { ...next, entries: [...result.value.entries, ...next.entries] }
        : next;
    if (!append || !selected.value) selected.value = next.entries[0]?.path ?? null;
    if (!next.total) status.value = t("devTools.diff.noChanges");
  } catch (cause: unknown) {
    error.value = toToolError(cause).detail;
  } finally {
    loading.value = false;
  }
}

async function loadMore(): Promise<void> {
  const current = result.value;
  if (!current) return;
  await compare(current.entries.length, true, current.limit);
}

async function loadAll(): Promise<void> {
  const current = result.value;
  if (!current) return;
  await compare(0, false, 5000);
}

async function createPatch(): Promise<void> {
  if (!leftPath.value.trim() || !rightPath.value.trim()) {
    error.value = t("devTools.diff.choosePaths");
    return;
  }
  const path = await ipc.pickSavePath("changes.patch");
  if (!path) return;
  try {
    const created = await ipc.toolDiffCreatePatch({
      left: leftPath.value.trim(),
      right: rightPath.value.trim(),
      outputPath: path,
    });
    toast.success(
      t("devTools.diff.patchCreated", { files: created.files, skipped: created.skipped.length }),
    );
  } catch (cause: unknown) {
    error.value = toToolError(cause).detail;
  }
}

async function applyPatch(): Promise<void> {
  const patchPath = await ipc.pickFile([
    { name: "Patch", extensions: ["patch", "diff"] },
    { name: t("database.allFiles"), extensions: ["*"] },
  ]);
  if (!patchPath) return;
  const targetDir = await ipc.pickDirectory();
  if (!targetDir) return;
  const approved = isTauri()
    ? await confirm(t("devTools.diff.applyConfirm", { dir: targetDir }), {
        title: t("devTools.diff.applyPatch"),
        kind: "warning",
      }).catch(() => false)
    : true;
  if (!approved) return;
  try {
    const applied = await ipc.toolDiffApplyPatch({ targetDir, patchPath });
    if (applied.failed) {
      error.value = t("devTools.diff.patchPartial", {
        applied: applied.applied,
        failed: applied.failed,
        detail: applied.errors.slice(0, 3).join("; "),
      });
    } else {
      toast.success(t("devTools.diff.patchApplied", { files: applied.applied }));
    }
  } catch (cause: unknown) {
    error.value = toToolError(cause).detail;
  }
}
</script>

<template>
  <ToolPanelFrame
    :title="t('devTools.tools.diff.title')"
    :description="t('devTools.tools.diff.description')"
    :icon="FileDiff"
  >
    <div class="mx-auto max-w-[1280px] space-y-3">
      <div
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline bg-well-soft px-3 py-2"
      >
        <button
          v-for="item in ['text', 'file', 'folder'] as Mode[]"
          :key="item"
          type="button"
          class="rounded-lg px-2.5 py-1 text-[10.5px] transition-colors"
          :class="
            mode === item
              ? 'bg-signal/15 text-signal'
              : 'text-muted-foreground hover:bg-overlay-3 hover:text-foreground'
          "
          @click="mode = item"
        >
          {{ t(`devTools.diff.mode.${item}`) }}
        </button>
        <span class="ml-auto flex items-center gap-1.5 text-[9.5px] text-muted-foreground">
          <Layers class="size-3" />
          {{ t("devTools.diff.modeHint") }}
        </span>
      </div>

      <template v-if="mode === 'text'">
        <div class="grid gap-3 lg:grid-cols-2">
          <div class="space-y-1">
            <p class="text-[11px] font-medium">{{ t("devTools.diff.left") }}</p>
            <textarea
              v-model="left"
              class="scrollbar-thin numeric h-[200px] w-full resize-y rounded-xl border border-hairline bg-well px-3 py-2 text-[11.5px] leading-relaxed outline-none focus:border-signal/50"
            />
          </div>
          <div class="space-y-1">
            <p class="text-[11px] font-medium">{{ t("devTools.diff.right") }}</p>
            <textarea
              v-model="right"
              class="scrollbar-thin numeric h-[200px] w-full resize-y rounded-xl border border-hairline bg-well px-3 py-2 text-[11.5px] leading-relaxed outline-none focus:border-signal/50"
            />
          </div>
        </div>

        <div
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline bg-well-soft px-3 py-2"
        >
          <FileDiff class="size-3.5 text-muted-foreground" />
          <span class="text-[11px] text-muted-foreground">
            {{
              t("devTools.diff.stats", {
                added: textResult.stats.added,
                removed: textResult.stats.removed,
              })
            }}
          </span>
          <Button
            variant="ghost"
            size="sm"
            class="ml-auto h-7 gap-1 text-[10.5px] text-muted-foreground"
            :disabled="!diffText"
            @click="copy('diff', diffText)"
          >
            <Check v-if="isCopied('diff')" class="size-3 text-signal" />
            <Copy v-else class="size-3" />
            {{ isCopied("diff") ? t("common.copiedShort") : t("tools.copy") }}
          </Button>
        </div>

        <p
          v-if="textResult.error"
          class="rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
        >
          {{ t("devTools.diff.tooLarge") }}
        </p>
        <div
          v-else
          class="scrollbar-thin max-h-[420px] overflow-auto rounded-xl border border-hairline"
        >
          <div
            v-for="(line, index) in textResult.lines"
            :key="index"
            class="flex items-start gap-2 border-b border-hairline/60 px-2 py-0.5 last:border-0"
            :class="tone[line.kind]"
          >
            <span class="numeric w-8 shrink-0 text-right text-[9.5px] opacity-60">{{
              line.leftNo ?? ""
            }}</span>
            <span class="numeric w-8 shrink-0 text-right text-[9.5px] opacity-60">{{
              line.rightNo ?? ""
            }}</span>
            <span class="numeric w-3 shrink-0 text-center text-[10px] font-semibold">{{
              marker[line.kind]
            }}</span>
            <span class="numeric min-w-0 flex-1 whitespace-pre-wrap break-all text-[11px]">{{
              line.text || " "
            }}</span>
          </div>
        </div>
      </template>

      <template v-else>
        <div class="grid gap-2 rounded-xl border border-hairline bg-well-soft p-3 lg:grid-cols-2">
          <div class="space-y-1">
            <p class="text-[10.5px] text-muted-foreground">{{ t("devTools.diff.leftPath") }}</p>
            <div class="flex gap-1.5">
              <Input
                v-model="leftPath"
                class="numeric h-8 min-w-0 flex-1 rounded-lg border-hairline-strong bg-well text-[11px]"
              />
              <Button
                variant="outline"
                size="sm"
                class="h-8 shrink-0 border-hairline-strong"
                @click="pickSide('left')"
              >
                <FolderOpen class="size-3.5" />
              </Button>
            </div>
          </div>
          <div class="space-y-1">
            <p class="text-[10.5px] text-muted-foreground">{{ t("devTools.diff.rightPath") }}</p>
            <div class="flex gap-1.5">
              <Input
                v-model="rightPath"
                class="numeric h-8 min-w-0 flex-1 rounded-lg border-hairline-strong bg-well text-[11px]"
              />
              <Button
                variant="outline"
                size="sm"
                class="h-8 shrink-0 border-hairline-strong"
                @click="pickSide('right')"
              >
                <FolderOpen class="size-3.5" />
              </Button>
            </div>
          </div>
          <div class="flex items-center gap-2 lg:col-span-2">
            <Button size="sm" class="h-8 gap-1 text-[11px]" :disabled="loading" @click="compare()">
              <RefreshCw class="size-3.5" :class="loading ? 'animate-spin' : ''" />
              {{ loading ? t("devTools.diff.comparing") : t("devTools.diff.compare") }}
            </Button>
            <Button
              variant="outline"
              size="sm"
              class="h-8 gap-1 border-hairline-strong text-[10.5px]"
              @click="createPatch"
            >
              <FilePlus2 class="size-3.5" />
              {{ t("devTools.diff.createPatch") }}
            </Button>
            <Button
              variant="outline"
              size="sm"
              class="h-8 gap-1 border-hairline-strong text-[10.5px]"
              @click="applyPatch"
            >
              <PackageCheck class="size-3.5" />
              {{ t("devTools.diff.applyPatch") }}
            </Button>
            <span class="ml-auto text-[9.5px] text-muted-foreground">{{
              t("devTools.diff.patchHint")
            }}</span>
          </div>
        </div>

        <p
          v-if="error"
          class="rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
        >
          {{ error }}
        </p>
        <p
          v-else-if="status"
          class="rounded-lg border border-hairline bg-well-soft px-3 py-2 text-[11px] text-muted-foreground"
        >
          {{ status }}
        </p>

        <template v-if="result">
          <div class="grid grid-cols-2 gap-2 md:grid-cols-5">
            <div
              v-for="item in [
                { key: 'added', value: result.summary.added, tone: 'text-signal' },
                { key: 'removed', value: result.summary.removed, tone: 'text-error' },
                { key: 'modified', value: result.summary.modified, tone: 'text-warn' },
                { key: 'same', value: result.summary.same, tone: 'text-muted-foreground' },
                { key: 'binary', value: result.summary.binary, tone: 'text-sky-400' },
              ]"
              :key="item.key"
              class="rounded-xl border border-hairline bg-well-soft px-3 py-2"
            >
              <p class="text-[9.5px] text-muted-foreground">
                {{ t(`devTools.diff.summary.${item.key}`) }}
              </p>
              <p class="numeric mt-0.5 text-[16px] font-semibold" :class="item.tone">
                {{ item.value }}
              </p>
            </div>
          </div>

          <div class="grid gap-3 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.3fr)]">
            <div class="overflow-hidden rounded-xl border border-hairline">
              <div
                class="flex items-center gap-2 border-b border-hairline bg-well-soft px-3 py-1.5"
              >
                <span class="text-[10.5px] font-medium">{{ t("devTools.diff.files") }}</span>
                <span class="numeric text-[9.5px] text-muted-foreground"
                  >{{ entries.length }} / {{ result.total }}</span
                >
                <Button
                  v-if="result.hasMore"
                  variant="ghost"
                  size="sm"
                  class="ml-auto h-6 text-[9.5px]"
                  @click="loadMore"
                >
                  {{ t("devTools.diff.loadMore") }}
                </Button>
                <Button
                  v-if="result.hasMore"
                  variant="ghost"
                  size="sm"
                  class="h-6 text-[9.5px]"
                  @click="loadAll"
                >
                  {{ t("devTools.diff.loadAll") }}
                </Button>
              </div>
              <div class="scrollbar-thin max-h-[420px] overflow-auto">
                <button
                  v-for="entry in entries"
                  :key="entry.path"
                  type="button"
                  class="flex w-full items-center gap-2 border-b border-hairline/60 px-3 py-1.5 text-left last:border-0 hover:bg-overlay-2"
                  :class="selectedEntry?.path === entry.path ? 'bg-signal/10' : ''"
                  @click="selected = entry.path"
                >
                  <span
                    class="w-12 shrink-0 text-[9.5px] font-semibold"
                    :class="statusTone[entry.status]"
                  >
                    {{ t(`devTools.diff.status.${entry.status}`) }}
                  </span>
                  <span class="numeric min-w-0 flex-1 truncate text-[10.5px]">{{
                    entry.path
                  }}</span>
                  <span class="numeric shrink-0 text-[9px] text-muted-foreground">{{
                    formatSize(entry.rightSize ?? entry.leftSize)
                  }}</span>
                  <span v-if="entry.binary" class="shrink-0 text-[9px] text-sky-400">BIN</span>
                </button>
                <p
                  v-if="!entries.length"
                  class="px-3 py-6 text-center text-[10.5px] text-muted-foreground"
                >
                  {{ t("devTools.diff.noChanges") }}
                </p>
              </div>
            </div>

            <div class="flex min-w-0 flex-col overflow-hidden rounded-xl border border-hairline">
              <div
                class="flex items-center gap-2 border-b border-hairline bg-well-soft px-3 py-1.5"
              >
                <span class="numeric truncate text-[10.5px] font-medium">{{
                  selectedEntry?.path ?? t("devTools.diff.preview")
                }}</span>
                <span v-if="selectedEntry" class="numeric ml-auto shrink-0 text-[9.5px] text-signal"
                  >+{{ selectedEntry.addedLines }}</span
                >
                <span v-if="selectedEntry" class="numeric shrink-0 text-[9.5px] text-error"
                  >-{{ selectedEntry.removedLines }}</span
                >
              </div>
              <div
                class="scrollbar-thin max-h-[420px] min-h-[180px] overflow-auto bg-well px-2 py-1.5"
              >
                <div
                  v-for="(line, index) in previewLines"
                  :key="index"
                  class="numeric whitespace-pre-wrap break-all text-[10px] leading-relaxed"
                  :class="line.tone"
                >
                  {{ line.text || " " }}
                </div>
                <p
                  v-if="selectedEntry?.binary"
                  class="py-6 text-center text-[10.5px] text-muted-foreground"
                >
                  {{ t("devTools.diff.binaryHint") }}
                </p>
                <p
                  v-else-if="selectedEntry && !previewLines.length"
                  class="py-6 text-center text-[10.5px] text-muted-foreground"
                >
                  {{ t("devTools.diff.noPreview") }}
                </p>
                <p
                  v-else-if="!selectedEntry"
                  class="py-6 text-center text-[10.5px] text-muted-foreground"
                >
                  {{ t("devTools.diff.selectFile") }}
                </p>
              </div>
            </div>
          </div>
        </template>
      </template>
    </div>
  </ToolPanelFrame>
</template>
