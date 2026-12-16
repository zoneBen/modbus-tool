<script setup lang="ts">
import {
  ArrowDownToLine,
  ArrowUpFromLine,
  CheckCircle2,
  FilePenLine,
  FileText,
  GitBranch,
  ListChecks,
  OctagonX,
  Play,
  Variable,
  Timer,
  RefreshCw,
  GitMerge,
} from "@lucide/vue";
import type { Component } from "vue";
import { useI18n } from "vue-i18n";
import { ACTION_META } from "@/lib/automation-templates";
import type { StepActionKind } from "@/types/automation";

const emit = defineEmits<{
  (event: "add", action: StepActionKind): void;
  (event: "add-condition"): void;
}>();

const { t } = useI18n();

const icons: Record<StepActionKind, Component> = {
  if: GitBranch,
  run: Play,
  upload: ArrowUpFromLine,
  download: ArrowDownToLine,
  wait_for: Timer,
  kill_process: OctagonX,
  template: FileText,
  lineinfile: FilePenLine,
  set_fact: Variable,
  assert: CheckCircle2,
  flush_handlers: RefreshCw,
  join: GitMerge,
};

const DRAG_MIME = "application/x-automation";
const fallbackIcon = ListChecks;

function iconFor(kind: StepActionKind): Component {
  return icons[kind] ?? fallbackIcon;
}

function onDragStart(event: DragEvent, action: StepActionKind): void {
  if (!event.dataTransfer) return;
  event.dataTransfer.setData(DRAG_MIME, JSON.stringify({ kind: "action", action }));
  event.dataTransfer.effectAllowed = "copy";
  event.dataTransfer.setData("text/plain", t(`automation.builder.actions.${action}`));
}

function onConditionDragStart(event: DragEvent): void {
  if (!event.dataTransfer) return;
  event.dataTransfer.setData(DRAG_MIME, JSON.stringify({ kind: "condition" }));
  event.dataTransfer.effectAllowed = "copy";
  event.dataTransfer.setData("text/plain", t("automation.builder.taskActions.condition"));
}
</script>

<template>
  <aside
    class="flex h-full min-h-0 w-[202px] shrink-0 flex-col border-r border-hairline bg-overlay-1"
  >
    <header
      class="flex h-[44px] shrink-0 items-center justify-between border-b border-hairline px-3"
    >
      <span class="text-[11px] font-semibold">{{ t("automation.builder.palette") }}</span>
      <span class="numeric text-[10px] text-muted-foreground">{{ ACTION_META.length + 1 }}</span>
    </header>
    <div class="scrollbar-thin min-h-0 flex-1 space-y-1.5 overflow-y-auto p-2.5">
      <p class="px-1 text-[9.5px] font-medium text-muted-foreground">
        {{ t("automation.builder.taskLevel") }}
      </p>
      <div
        role="button"
        tabindex="0"
        draggable="true"
        class="group flex w-full cursor-grab items-start gap-2 rounded-lg border border-signal/25 bg-signal/5 px-2 py-2 text-left transition-colors hover:border-signal/45 hover:bg-signal/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-signal/40 active:cursor-grabbing"
        :title="t('automation.builder.taskActions.conditionHint')"
        @dragstart="onConditionDragStart"
        @click="emit('add-condition')"
        @keydown.enter.prevent="emit('add-condition')"
        @keydown.space.prevent="emit('add-condition')"
      >
        <span
          class="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-md border border-signal/25 bg-signal/10 text-signal"
        >
          <GitBranch class="size-3.5" />
        </span>
        <span class="min-w-0">
          <span class="block truncate text-[11.5px] font-medium">
            {{ t("automation.builder.taskActions.condition") }}
          </span>
          <span class="mt-0.5 line-clamp-2 block text-[9.5px] leading-snug text-muted-foreground">
            {{ t("automation.builder.taskActions.conditionHint") }}
          </span>
        </span>
      </div>
      <p class="px-1 pt-1.5 text-[9.5px] font-medium text-muted-foreground">
        {{ t("automation.builder.taskActions.stepActions") }}
      </p>
      <div
        v-for="meta in ACTION_META"
        :key="meta.kind"
        role="button"
        tabindex="0"
        draggable="true"
        class="group flex w-full cursor-grab items-start gap-2 rounded-lg border border-hairline bg-well-soft px-2 py-2 text-left transition-colors hover:border-signal/30 hover:bg-well focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-signal/40 active:cursor-grabbing"
        :title="t(meta.descriptionKey)"
        @dragstart="onDragStart($event, meta.kind)"
        @click="emit('add', meta.kind)"
        @keydown.enter.prevent="emit('add', meta.kind)"
        @keydown.space.prevent="emit('add', meta.kind)"
      >
        <span
          class="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-md border border-hairline bg-well text-muted-foreground transition-colors group-hover:border-signal/30 group-hover:text-signal"
        >
          <component :is="iconFor(meta.kind)" class="size-3.5" />
        </span>
        <span class="min-w-0">
          <span class="block truncate text-[11.5px] font-medium">{{ t(meta.labelKey) }}</span>
          <span class="mt-0.5 line-clamp-2 block text-[9.5px] leading-snug text-muted-foreground">
            {{ t(meta.descriptionKey) }}
          </span>
        </span>
      </div>
      <p class="px-1 pt-1 text-[9.5px] leading-relaxed text-muted-foreground">
        {{ t("automation.builder.selectStepHint") }}
      </p>
    </div>
  </aside>
</template>
