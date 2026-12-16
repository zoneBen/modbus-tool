<script setup lang="ts">
import {
  ChevronLeft,
  ChevronRight,
  Download,
  FileArchive,
  FolderInput,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Search,
  Trash2,
  X,
} from "@lucide/vue";
import { computed, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import RunTaskDialog from "@/components/automation/RunTaskDialog.vue";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import { useAutomationStore } from "@/stores/automation";
import { useSettingsStore } from "@/stores/settings";
import type { PackageSource, TaskGroup, TaskVersion } from "@/types/automation";

const emit = defineEmits<{
  (event: "new"): void;
  (event: "edit", payload: { taskCode: string; md5: string; source: PackageSource }): void;
  (event: "view-history", historyId: string): void;
}>();

const { t } = useI18n();
const automation = useAutomationStore();
const settings = useSettingsStore();
const busyKey = ref<string | null>(null);
const runOpen = ref(false);
const runTaskCode = ref("");
const runMd5 = ref("");
const runCommand = ref<string | null>(null);

const PAGE_SIZE = 8;
const searchQuery = ref("");
const page = ref(1);

const normalizedQuery = computed(() => searchQuery.value.trim().toLowerCase());

const filteredGroups = computed<TaskGroup[]>(() => {
  const query = normalizedQuery.value;
  if (!query) return automation.taskGroups;
  const result: TaskGroup[] = [];
  for (const group of automation.taskGroups) {
    const groupText = `${group.name} ${group.taskCode}`.toLowerCase();
    if (groupText.includes(query)) {
      result.push(group);
      continue;
    }
    const versions = group.versions.filter((version) =>
      `${version.name} ${version.author} ${version.version} ${version.taskType} ${version.taskCode}`
        .toLowerCase()
        .includes(query),
    );
    if (versions.length) result.push({ ...group, versions });
  }
  return result;
});

const totalGroups = computed(() => filteredGroups.value.length);
const totalPages = computed(() => Math.max(1, Math.ceil(totalGroups.value / PAGE_SIZE)));
const pagedGroups = computed(() =>
  filteredGroups.value.slice((page.value - 1) * PAGE_SIZE, page.value * PAGE_SIZE),
);

watch(normalizedQuery, () => {
  page.value = 1;
});

watch(totalPages, (pages) => {
  if (page.value > pages) page.value = pages;
});

function clearSearch(): void {
  searchQuery.value = "";
}

function previousPage(): void {
  if (page.value > 1) page.value -= 1;
}

function nextPage(): void {
  if (page.value < totalPages.value) page.value += 1;
}

function keyOf(taskCode: string, md5: string): string {
  return `${taskCode}/${md5}`;
}

async function refresh(): Promise<void> {
  await automation.refreshTasks(settings.automationServerUrl);
  if (!automation.projects.length) void automation.refreshProjects().catch(() => undefined);
}

async function download(version: TaskVersion): Promise<void> {
  const key = keyOf(version.taskCode, version.md5);
  busyKey.value = key;
  try {
    const saved = await automation.downloadTask(
      settings.automationServerUrl,
      version.taskCode,
      version.md5,
    );
    toast.success(t("automation.tasks.downloadSuccess"), {
      description: `${saved.name} ${saved.version}`,
    });
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busyKey.value = null;
  }
}

async function remove(version: TaskVersion): Promise<void> {
  if (
    !window.confirm(
      t("automation.tasks.deleteConfirm", { code: version.taskCode, md5: version.md5 }),
    )
  )
    return;
  const key = keyOf(version.taskCode, version.md5);
  busyKey.value = key;
  try {
    await automation.deleteLocalTask(settings.automationServerUrl, version.taskCode, version.md5);
    toast.success(t("automation.tasks.deleteSuccess"));
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busyKey.value = null;
  }
}

async function importZip(): Promise<void> {
  const path = await ipc.pickFile([{ name: "Task zip", extensions: ["zip"] }]);
  if (!path) return;
  busyKey.value = "__import__";
  try {
    const saved = await automation.importTaskZip(settings.automationServerUrl, path);
    toast.success(t("automation.tasks.importSuccess"), {
      description: `${saved.name} ${saved.version}`,
    });
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busyKey.value = null;
  }
}

async function exportZip(version: TaskVersion): Promise<void> {
  const path = await ipc.pickSavePath(`${version.taskCode}-${version.md5.slice(0, 8)}.zip`);
  if (!path) return;
  const key = keyOf(version.taskCode, version.md5);
  busyKey.value = key;
  try {
    await automation.exportTaskZip(version.taskCode, version.md5, path);
    toast.success(t("automation.tasks.exportSuccess"));
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busyKey.value = null;
  }
}

async function edit(version: TaskVersion): Promise<void> {
  const key = keyOf(version.taskCode, version.md5);
  busyKey.value = key;
  try {
    const source = await automation.loadTaskSource(version.taskCode, version.md5);
    emit("edit", { taskCode: version.taskCode, md5: version.md5, source });
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busyKey.value = null;
  }
}

function run(version: TaskVersion): void {
  runTaskCode.value = version.taskCode;
  runMd5.value = version.md5;
  runCommand.value = null;
  runOpen.value = true;
}

function statusLabel(status: TaskVersion["status"]): string {
  if (status === "local_only") return t("automation.tasks.local");
  if (status === "downloaded") return t("automation.tasks.downloaded");
  if (status === "upgradable") return t("automation.tasks.upgradable");
  return t("automation.tasks.notDownloaded");
}

function statusClass(status: TaskVersion["status"]): string {
  if (status === "local_only") return "border-sim/25 bg-sim/10 text-sim";
  if (status === "downloaded") return "border-signal/25 bg-signal/10 text-signal";
  if (status === "upgradable") return "border-warn/25 bg-warn/10 text-warn";
  return "border-hairline bg-well text-muted-foreground";
}

onMounted(() => {
  void refresh();
});
</script>

<template>
  <section class="flex min-h-0 min-w-0 flex-1 flex-col p-3">
    <header class="mb-3 flex shrink-0 flex-wrap items-start justify-between gap-3">
      <div class="min-w-0">
        <h2 class="text-[14px] font-semibold tracking-tight">{{ t("automation.tasks.title") }}</h2>
        <p class="mt-0.5 text-[11px] text-muted-foreground">{{ t("automation.tasks.subtitle") }}</p>
      </div>
      <div class="flex shrink-0 flex-wrap items-center gap-1.5">
        <Button variant="outline" size="sm" class="h-8 gap-1.5 text-[11px]" @click="importZip">
          <FolderInput class="size-3.5" />
          {{ t("automation.tasks.importZip") }}
        </Button>
        <Button
          variant="outline"
          size="sm"
          class="h-8 gap-1.5 text-[11px]"
          :disabled="automation.tasksLoading"
          @click="refresh"
        >
          <RefreshCw class="size-3.5" :class="{ 'animate-spin': automation.tasksLoading }" />
          {{ t("automation.tasks.refresh") }}
        </Button>
        <Button size="sm" class="h-8 gap-1.5 text-[11px]" @click="emit('new')">
          <Plus class="size-3.5" />
          {{ t("automation.tasks.newTask") }}
        </Button>
      </div>
    </header>

    <div class="mb-2 flex shrink-0 flex-wrap items-center gap-2">
      <div class="relative min-w-[220px] max-w-[420px] flex-1">
        <Search
          class="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground"
        />
        <Input
          v-model="searchQuery"
          class="h-8 w-full rounded-lg border-hairline-strong bg-well pl-8 pr-8 text-[11px]"
          :placeholder="t('automation.tasks.searchPlaceholder')"
        />
        <button
          v-if="searchQuery"
          type="button"
          class="absolute right-2 top-1/2 flex size-5 -translate-y-1/2 items-center justify-center rounded text-muted-foreground hover:bg-overlay-3 hover:text-foreground"
          :aria-label="t('automation.tasks.clearSearch')"
          :title="t('automation.tasks.clearSearch')"
          @click="clearSearch"
        >
          <X class="size-3.5" />
        </button>
      </div>
      <span class="numeric text-[10.5px] text-muted-foreground">
        {{ t("automation.tasks.totalTasks", { total: totalGroups }) }}
      </span>
    </div>

    <p
      v-if="automation.remoteError"
      class="mb-2 shrink-0 rounded-lg border border-warn/25 bg-warn/10 px-3 py-2 text-[11px] text-warn"
    >
      {{ t("automation.tasks.remoteError", { message: automation.remoteError }) }}
    </p>

    <div
      class="scrollbar-thin min-h-0 flex-1 overflow-y-auto rounded-xl border border-hairline bg-well-soft"
    >
      <div
        v-if="!automation.taskGroups.length"
        class="flex h-full min-h-[240px] flex-col items-center justify-center gap-3 p-8 text-center"
      >
        <span
          class="flex size-11 items-center justify-center rounded-2xl border border-sim/25 bg-sim/10 text-sim"
        >
          <FileArchive class="size-5" />
        </span>
        <p class="text-[11px] text-muted-foreground">{{ t("automation.tasks.empty") }}</p>
        <div class="flex gap-2">
          <Button variant="outline" size="sm" class="h-8 gap-1.5 text-[11px]" @click="importZip">
            <FolderInput class="size-3.5" />
            {{ t("automation.tasks.importZip") }}
          </Button>
          <Button size="sm" class="h-8 gap-1.5 text-[11px]" @click="emit('new')">
            <Plus class="size-3.5" />
            {{ t("automation.tasks.newTask") }}
          </Button>
        </div>
      </div>

      <div
        v-else-if="!filteredGroups.length"
        class="flex h-full min-h-[240px] flex-col items-center justify-center gap-3 p-8 text-center"
      >
        <span
          class="flex size-11 items-center justify-center rounded-2xl border border-hairline bg-well text-muted-foreground"
        >
          <Search class="size-5" />
        </span>
        <p class="text-[11px] text-muted-foreground">{{ t("automation.tasks.searchEmpty") }}</p>
        <Button variant="outline" size="sm" class="h-8 text-[11px]" @click="clearSearch">
          {{ t("automation.tasks.clearSearch") }}
        </Button>
      </div>

      <div v-else class="divide-y divide-hairline">
        <section v-for="group in pagedGroups" :key="group.taskCode">
          <header class="flex items-center justify-between gap-2 bg-well px-3.5 py-2">
            <div class="min-w-0">
              <p class="truncate text-[12px] font-semibold">{{ group.name }}</p>
              <p class="numeric truncate text-[10px] text-muted-foreground">{{ group.taskCode }}</p>
            </div>
            <span
              class="numeric rounded-md border border-hairline bg-well-soft px-1.5 py-0.5 text-[10px] text-muted-foreground"
            >
              {{ group.versions.length }}
            </span>
          </header>
          <table class="min-w-full text-left text-[11px]">
            <tbody>
              <tr
                v-for="version in group.versions"
                :key="`${version.taskCode}-${version.md5}`"
                class="border-t border-hairline transition-colors hover:bg-overlay-1"
              >
                <td class="max-w-[260px] px-3.5 py-2.5">
                  <p class="truncate font-medium">{{ version.name }}</p>
                  <p class="numeric truncate text-[10px] text-muted-foreground">
                    {{ version.author || "—" }} · {{ version.md5.slice(0, 12) }}
                  </p>
                </td>
                <td class="numeric whitespace-nowrap px-3 py-2.5 text-muted-foreground">
                  {{ version.version || "—" }}
                </td>
                <td class="px-3 py-2.5">
                  <span
                    class="rounded-full border px-2 py-0.5 text-[10px]"
                    :class="statusClass(version.status)"
                  >
                    {{ statusLabel(version.status) }}
                  </span>
                </td>
                <td class="whitespace-nowrap px-3.5 py-2.5 text-right">
                  <div class="inline-flex items-center gap-1">
                    <Button
                      v-if="version.status !== 'not_downloaded'"
                      size="sm"
                      class="h-7 gap-1 px-2 text-[10.5px]"
                      :disabled="busyKey === keyOf(version.taskCode, version.md5)"
                      @click="run(version)"
                    >
                      <Play class="size-3" />
                      {{ t("automation.common.run") }}
                    </Button>
                    <Button
                      v-if="version.status !== 'not_downloaded'"
                      variant="ghost"
                      size="sm"
                      class="h-7 gap-1 px-1.5 text-[10.5px]"
                      :disabled="busyKey === keyOf(version.taskCode, version.md5)"
                      @click="edit(version)"
                    >
                      <Pencil class="size-3" />
                      {{ t("automation.tasks.edit") }}
                    </Button>
                    <Button
                      v-if="version.status !== 'not_downloaded'"
                      variant="ghost"
                      size="sm"
                      class="h-7 gap-1 px-1.5 text-[10.5px]"
                      :disabled="busyKey === keyOf(version.taskCode, version.md5)"
                      @click="exportZip(version)"
                    >
                      <Download class="size-3" />
                      {{ t("automation.tasks.exportZip") }}
                    </Button>
                    <Button
                      v-if="version.status !== 'local_only'"
                      variant="outline"
                      size="sm"
                      class="h-7 gap-1 border-rx/25 px-2 text-[10.5px] text-rx"
                      :disabled="busyKey === keyOf(version.taskCode, version.md5)"
                      @click="download(version)"
                    >
                      <RefreshCw
                        v-if="busyKey === keyOf(version.taskCode, version.md5)"
                        class="size-3 animate-spin"
                      />
                      <Download v-else class="size-3" />
                      {{
                        busyKey === keyOf(version.taskCode, version.md5)
                          ? t("automation.tasks.downloading")
                          : t("automation.common.download")
                      }}
                    </Button>
                    <Button
                      v-if="version.status !== 'not_downloaded'"
                      variant="ghost"
                      size="sm"
                      class="h-7 gap-1 px-1.5 text-[10.5px] text-error"
                      :disabled="busyKey === keyOf(version.taskCode, version.md5)"
                      @click="remove(version)"
                    >
                      <Trash2 class="size-3" />
                    </Button>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
        </section>
      </div>
    </div>

    <footer
      v-if="automation.taskGroups.length && filteredGroups.length"
      class="mt-2 flex shrink-0 flex-wrap items-center justify-between gap-2 text-[10.5px] text-muted-foreground"
    >
      <span class="numeric">
        {{ t("automation.tasks.totalTasks", { total: totalGroups }) }}
      </span>
      <div class="flex items-center gap-1.5">
        <Button
          variant="outline"
          size="sm"
          class="h-7 gap-1 px-2 text-[10.5px]"
          :disabled="page <= 1"
          @click="previousPage"
        >
          <ChevronLeft class="size-3.5" />
          {{ t("automation.tasks.prevPage") }}
        </Button>
        <span class="numeric px-1">
          {{ t("automation.tasks.pageInfo", { page, pages: totalPages }) }}
        </span>
        <Button
          variant="outline"
          size="sm"
          class="h-7 gap-1 px-2 text-[10.5px]"
          :disabled="page >= totalPages"
          @click="nextPage"
        >
          {{ t("automation.tasks.nextPage") }}
          <ChevronRight class="size-3.5" />
        </Button>
      </div>
    </footer>

    <RunTaskDialog
      v-model:open="runOpen"
      :task-code="runTaskCode"
      :md5="runMd5"
      :initial-command="runCommand"
      @view-history="(historyId) => emit('view-history', historyId)"
    />
  </section>
</template>
