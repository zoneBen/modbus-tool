<script setup lang="ts">
import { FolderPlus, Pencil, Plus, RefreshCw, Trash2 } from "@lucide/vue";
import { onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import ProjectDialog from "@/components/automation/ProjectDialog.vue";
import { Button } from "@/components/ui/button";
import { toolErrorText } from "@/lib/tool-error";
import { useAutomationStore } from "@/stores/automation";
import { useSshStore } from "@/stores/ssh";
import type { AutomationProject } from "@/types/automation";

const { t } = useI18n();
const automation = useAutomationStore();
const ssh = useSshStore();
const dialogOpen = ref(false);
const editing = ref<AutomationProject | null>(null);
const loading = ref(false);

async function refresh(): Promise<void> {
  loading.value = true;
  try {
    await automation.refreshProjects();
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    loading.value = false;
  }
}

function create(): void {
  editing.value = null;
  dialogOpen.value = true;
}

function edit(project: AutomationProject): void {
  editing.value = project;
  dialogOpen.value = true;
}

async function remove(project: AutomationProject): Promise<void> {
  if (!window.confirm(t("automation.projects.deleteConfirm", { name: project.name }))) return;
  try {
    await automation.deleteProject(project.id);
    toast.success(t("automation.projects.deleted"));
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  }
}

onMounted(() => {
  void ssh.init().catch(() => undefined);
  void refresh();
});
</script>

<template>
  <section class="flex min-h-0 min-w-0 flex-1 flex-col p-3">
    <header class="mb-3 flex shrink-0 items-start justify-between gap-3">
      <div class="min-w-0">
        <h2 class="text-[14px] font-semibold tracking-tight">
          {{ t("automation.projects.title") }}
        </h2>
        <p class="mt-0.5 text-[11px] text-muted-foreground">
          {{ t("automation.projects.subtitle") }}
        </p>
      </div>
      <div class="flex shrink-0 items-center gap-1.5">
        <Button
          variant="outline"
          size="sm"
          class="h-8 gap-1.5 text-[11px]"
          :disabled="loading"
          @click="refresh"
        >
          <RefreshCw class="size-3.5" :class="{ 'animate-spin': loading }" />
          {{ t("automation.common.refresh") }}
        </Button>
        <Button size="sm" class="h-8 gap-1.5 text-[11px]" @click="create">
          <Plus class="size-3.5" />
          {{ t("automation.projects.newProject") }}
        </Button>
      </div>
    </header>

    <div class="scrollbar-thin min-h-0 flex-1 overflow-y-auto">
      <div
        v-if="!automation.projects.length"
        class="flex h-full min-h-[240px] flex-col items-center justify-center gap-3 rounded-xl border border-dashed border-hairline bg-well-soft p-8 text-center"
      >
        <span
          class="flex size-11 items-center justify-center rounded-2xl border border-rx/25 bg-rx/10 text-rx"
        >
          <FolderPlus class="size-5" />
        </span>
        <p class="text-[12px] text-muted-foreground">{{ t("automation.projects.empty") }}</p>
        <Button size="sm" class="h-8 gap-1.5 text-[11px]" @click="create">
          <Plus class="size-3.5" />
          {{ t("automation.projects.newProject") }}
        </Button>
      </div>

      <div v-else class="grid gap-2.5 xl:grid-cols-2">
        <article
          v-for="project in automation.projects"
          :key="project.id"
          class="rounded-xl border border-hairline bg-well-soft p-3 transition-colors hover:border-hairline-strong"
        >
          <div class="flex items-start gap-2">
            <div class="min-w-0 flex-1">
              <h3 class="truncate text-[12.5px] font-semibold">{{ project.name }}</h3>
              <p
                class="mt-0.5 flex flex-wrap gap-x-2 gap-y-0.5 text-[10.5px] text-muted-foreground"
              >
                <span v-if="project.soft">{{ project.soft }}</span>
                <span v-if="project.os">{{ project.os }}</span>
                <span v-if="project.arch">{{ project.arch }}</span>
                <span class="numeric">{{
                  t("automation.projects.hostCount", { count: project.hosts.length })
                }}</span>
              </p>
            </div>
            <div class="flex shrink-0 items-center gap-1">
              <Button
                variant="ghost"
                size="sm"
                class="h-7 gap-1 px-1.5 text-[10.5px]"
                @click="edit(project)"
              >
                <Pencil class="size-3" />
                {{ t("automation.common.edit") }}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                class="h-7 gap-1 px-1.5 text-[10.5px] text-error"
                @click="remove(project)"
              >
                <Trash2 class="size-3" />
                {{ t("automation.common.delete") }}
              </Button>
            </div>
          </div>
          <div class="mt-2 flex flex-wrap gap-1.5">
            <span
              v-for="host in project.hosts"
              :key="`${project.id}-${host.profileId}-${host.ip}`"
              class="numeric inline-flex items-center gap-1 rounded-md border border-hairline bg-well px-1.5 py-1 text-[10px] text-muted-foreground"
            >
              <span class="size-1.5 rounded-full bg-signal" />
              {{ host.username }}@{{ host.ip }}:{{ host.port }}
              <span v-if="host.code" class="text-muted-foreground/80">({{ host.code }})</span>
            </span>
          </div>
        </article>
      </div>
    </div>

    <ProjectDialog v-model:open="dialogOpen" :project="editing" @saved="refresh" />
  </section>
</template>
