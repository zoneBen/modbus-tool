<script setup lang="ts">
import { FolderKanban, History, ListChecks, Megaphone } from "@lucide/vue";
import type { Component } from "vue";
import { computed, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import AnnouncementsPanel from "@/components/automation/AnnouncementsPanel.vue";
import HistoryPanel from "@/components/automation/HistoryPanel.vue";
import ProjectsPanel from "@/components/automation/ProjectsPanel.vue";
import TaskLibraryPanel from "@/components/automation/TaskLibraryPanel.vue";
import TaskBuilder from "@/components/automation/builder/TaskBuilder.vue";
import { Input } from "@/components/ui/input";
import { useAutomationStore } from "@/stores/automation";
import { useSettingsStore } from "@/stores/settings";
import type { PackageSource } from "@/types/automation";

type AutomationTab = "tasks" | "projects" | "history" | "announcements";

const props = defineProps<{ initialHistoryId?: string | null }>();

const { t } = useI18n();
const automation = useAutomationStore();
const uiSettings = useSettingsStore();
const activeTab = ref<AutomationTab>("tasks");
const builderOpen = ref(false);
const builderSource = ref<PackageSource | null>(null);
const historyTarget = ref<string | null>(null);
const serverUrl = computed({
  get: () => uiSettings.automationServerUrl,
  set: (value: string) => uiSettings.setAutomationServerUrl(value),
});

const tabs = computed<
  Array<{ id: AutomationTab; label: string; description: string; icon: Component }>
>(() => [
  {
    id: "tasks",
    label: t("automation.tabs.tasks"),
    description: t("automation.tasks.subtitle"),
    icon: ListChecks,
  },
  {
    id: "projects",
    label: t("automation.tabs.projects"),
    description: t("automation.projects.subtitle"),
    icon: FolderKanban,
  },
  {
    id: "history",
    label: t("automation.tabs.history"),
    description: t("automation.history.subtitle"),
    icon: History,
  },
  {
    id: "announcements",
    label: t("automation.tabs.announcements"),
    description: t("automation.announcements.subtitle"),
    icon: Megaphone,
  },
]);

async function refreshTab(tab: AutomationTab): Promise<void> {
  try {
    if (tab === "tasks") {
      await automation.refreshTasks(uiSettings.automationServerUrl);
    } else if (tab === "projects") {
      await automation.refreshProjects();
    } else if (tab === "history") {
      await automation.refreshHistory({ page: 1 });
      if (!automation.projects.length) await automation.refreshProjects();
    } else {
      await automation.refreshAnnouncements(uiSettings.automationServerUrl);
    }
  } catch {
    // panels surface their own errors
  }
}

watch(activeTab, (tab) => {
  if (!builderOpen.value) void refreshTab(tab);
});

function openNewTask(): void {
  builderSource.value = null;
  builderOpen.value = true;
}

function openEditTask(payload: { taskCode: string; md5: string; source: PackageSource }): void {
  builderSource.value = {
    ...payload.source,
    baseTaskCode: payload.taskCode,
    baseMd5: payload.md5,
  };
  builderOpen.value = true;
}

async function onBuilderBack(): Promise<void> {
  builderOpen.value = false;
  builderSource.value = null;
  await refreshTab("tasks");
}

async function onBuilderSaved(): Promise<void> {
  builderOpen.value = false;
  builderSource.value = null;
  activeTab.value = "tasks";
  await refreshTab("tasks");
}

function openHistory(historyId: string): void {
  historyTarget.value = historyId;
  activeTab.value = "history";
  if (!builderOpen.value) {
    // HistoryPanel will open the record when it mounts; if it is already
    // mounted, its prop watcher handles the change.
    void refreshTab("history");
  }
}

watch(
  () => props.initialHistoryId,
  (historyId) => {
    if (!historyId) return;
    historyTarget.value = historyId;
    activeTab.value = "history";
    builderOpen.value = false;
    void refreshTab("history");
  },
  { immediate: true },
);

onMounted(async () => {
  await automation.init();
  await refreshTab(activeTab.value);
});
</script>

<template>
  <div class="flex min-h-0 min-w-0 flex-1">
    <aside class="flex h-full w-[244px] shrink-0 flex-col border-r border-hairline bg-overlay-1">
      <div class="flex h-[52px] shrink-0 items-center justify-between px-4">
        <div class="min-w-0">
          <p class="truncate text-[13px] font-semibold tracking-tight">
            {{ t("automation.title") }}
          </p>
          <p class="mt-0.5 truncate text-[11px] text-muted-foreground">
            {{ t("automation.subtitle") }}
          </p>
        </div>
        <span
          class="numeric rounded border border-hairline bg-well px-1.5 py-0.5 text-[10px] text-muted-foreground"
        >
          {{ automation.taskGroups.length.toString().padStart(2, "0") }}
        </span>
      </div>

      <nav class="scrollbar-thin min-h-0 flex-1 space-y-1 overflow-y-auto px-2.5 pb-3">
        <button
          v-for="tab in tabs"
          :key="tab.id"
          type="button"
          class="group relative flex w-full items-start gap-2.5 rounded-xl border px-2.5 py-2.5 text-left transition-all duration-200"
          :class="
            tab.id === activeTab && !builderOpen
              ? 'border-hairline-strong bg-signal/10 text-signal shadow-lg shadow-black/20'
              : 'border-transparent hover:border-hairline hover:bg-overlay-1'
          "
          @click="
            () => {
              builderOpen = false;
              activeTab = tab.id;
              if (tab.id === 'history' && historyTarget) historyTarget = null;
            }
          "
        >
          <span
            v-if="tab.id === activeTab && !builderOpen"
            class="absolute inset-y-3 left-0 w-[2px] rounded-full bg-signal"
          />
          <span
            class="mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg border"
            :class="
              tab.id === activeTab && !builderOpen
                ? 'border-signal/25 bg-signal/10 text-signal'
                : 'border-hairline bg-well text-muted-foreground group-hover:text-foreground'
            "
          >
            <component :is="tab.icon" class="size-3.5" />
          </span>
          <span class="min-w-0 flex-1">
            <span class="block truncate text-[12px] font-medium">{{ tab.label }}</span>
            <span
              class="mt-0.5 line-clamp-2 block text-[10.5px] leading-relaxed text-muted-foreground"
            >
              {{ tab.description }}
            </span>
          </span>
        </button>
      </nav>

      <div class="shrink-0 space-y-1.5 border-t border-hairline px-3 py-2.5">
        <p class="text-[10px] text-muted-foreground">{{ t("automation.settings.serverUrl") }}</p>
        <Input
          v-model="serverUrl"
          class="numeric h-7 rounded-md border-hairline-strong bg-well text-[10.5px]"
          placeholder="http://dtct-tool.mrcong.cn:300"
        />
        <p class="text-[9.5px] leading-relaxed text-muted-foreground">
          {{ t("automation.settings.serverUrlHint") }}
        </p>
      </div>
    </aside>

    <TaskBuilder
      v-if="builderOpen"
      class="min-h-0"
      :source="builderSource"
      @back="onBuilderBack"
      @saved="onBuilderSaved"
    />
    <TaskLibraryPanel
      v-else-if="activeTab === 'tasks'"
      @new="openNewTask"
      @edit="openEditTask"
      @view-history="openHistory"
    />
    <ProjectsPanel v-else-if="activeTab === 'projects'" />
    <HistoryPanel v-else-if="activeTab === 'history'" :initial-history-id="historyTarget" />
    <AnnouncementsPanel v-else />
  </div>
</template>
