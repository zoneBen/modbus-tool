<script setup lang="ts">
import { ArrowDown, ArrowUp, Copy, GripVertical, Trash2 } from "@lucide/vue";
import { computed, defineAsyncComponent, ref } from "vue";
import { useI18n } from "vue-i18n";
import type { StepDraft } from "@/types/automation";

const props = defineProps<{
  step: StepDraft;
  selected: boolean;
  index: number;
  total: number;
  selectedStepUid?: string | null;
}>();
const emit = defineEmits<{
  (event: "select"): void;
  (event: "action", action: "up" | "down" | "duplicate" | "delete"): void;
  (event: "drop-before", payload: unknown): void;
  (event: "select-step", uid: string): void;
  (event: "focus-list", listId: string): void;
  (event: "drop", payload: { listId: string; index: number; data: unknown }): void;
  (
    event: "step-action",
    payload: { listId: string; uid: string; action: "up" | "down" | "duplicate" | "delete" },
  ): void;
}>();

const StepList = defineAsyncComponent(() => import("./StepList.vue"));

const { t } = useI18n();
const dragOver = ref(false);
const DRAG_MIME = "application/x-automation";

const actionLabel = computed(() => t(`automation.builder.actions.${props.step.action}`));
const summary = computed(() => {
  if (props.step.name.trim()) return props.step.name.trim();
  if (props.step.action === "run") {
    const line = props.step.run.split("\n").find((item) => item.trim()) ?? "";
    return line.trim().slice(0, 72) || props.step.action;
  }
  if (props.step.action === "upload") return `${props.step.uploadSrc} → ${props.step.uploadDst}`;
  if (props.step.action === "download")
    return `${props.step.downloadSrc} → ${props.step.downloadDst}`;
  if (props.step.action === "wait_for") {
    return props.step.waitMode === "file"
      ? props.step.waitFile
      : props.step.waitMode === "process"
        ? props.step.waitProcess
        : props.step.waitMode === "command"
          ? props.step.waitCommand
          : props.step.waitJob;
  }
  if (props.step.action === "kill_process") return props.step.killPattern;
  if (props.step.action === "template")
    return props.step.templateSrc || `${props.step.templateContent.length} chars`;
  if (props.step.action === "lineinfile") return props.step.linePath;
  if (props.step.action === "set_fact") return `${props.step.factRows.length} var(s)`;
  if (props.step.action === "assert") return props.step.assertThat;
  if (props.step.action === "if") return props.step.ifExpr;
  return "";
});

function onDragStart(event: DragEvent): void {
  if (!event.dataTransfer) return;
  event.stopPropagation();
  event.dataTransfer.setData(DRAG_MIME, JSON.stringify({ kind: "step", uid: props.step.uid }));
  event.dataTransfer.effectAllowed = "move";
}

function onDragOver(event: DragEvent): void {
  event.preventDefault();
  if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
  dragOver.value = true;
}

function onDrop(event: DragEvent): void {
  event.preventDefault();
  event.stopPropagation();
  dragOver.value = false;
  const raw = event.dataTransfer?.getData(DRAG_MIME);
  if (!raw) return;
  try {
    emit("drop-before", JSON.parse(raw));
  } catch {
    // ignore malformed payloads
  }
}
</script>

<template>
  <div
    class="group relative rounded-lg border transition-all"
    :data-step-uid="step.uid"
    :data-step-action="step.action"
    :class="[
      selected
        ? 'border-signal/45 bg-signal/5 shadow-sm shadow-signal/10'
        : 'border-hairline bg-well hover:border-hairline-strong',
      dragOver ? 'ring-2 ring-signal/40' : '',
    ]"
    @dragover="onDragOver"
    @dragleave="dragOver = false"
    @drop="onDrop"
    @click="emit('select')"
  >
    <div class="flex items-start gap-1.5 px-2 py-1.5">
      <span
        class="mt-0.5 inline-flex cursor-grab text-muted-foreground/60 hover:text-foreground group-hover:text-muted-foreground active:cursor-grabbing"
        draggable="true"
        @dragstart.stop="onDragStart"
        @click.stop
      >
        <GripVertical class="size-3.5" />
      </span>
      <span class="min-w-0 flex-1">
        <span class="flex items-center gap-1.5">
          <span
            class="rounded border border-hairline bg-well-soft px-1.5 py-0.5 text-[9.5px] font-medium text-signal"
          >
            {{ actionLabel }}
          </span>
          <span v-if="step.name.trim()" class="truncate text-[11px] font-medium">{{
            step.name
          }}</span>
          <span v-if="step.become" class="rounded bg-warn/10 px-1 text-[9px] text-warn">sudo</span>
          <span v-if="step.ignoreErrors" class="rounded bg-warn/10 px-1 text-[9px] text-warn"
            >ignore</span
          >
          <span v-if="step.background" class="rounded bg-sim/10 px-1 text-[9px] text-sim">bg</span>
          <span v-if="step.async" class="rounded bg-sim/10 px-1 text-[9px] text-sim">async</span>
          <span v-if="step.loopMode !== 'none'" class="rounded bg-rx/10 px-1 text-[9px] text-rx"
            >loop</span
          >
        </span>
        <span
          v-if="summary"
          class="mt-0.5 block truncate font-mono text-[10px] text-muted-foreground"
          :title="summary"
        >
          {{ summary }}
        </span>
        <span
          v-if="step.register.trim()"
          class="numeric mt-0.5 block truncate text-[9.5px] text-muted-foreground"
        >
          register → {{ step.register }}
        </span>
      </span>
      <span
        class="flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100"
      >
        <button
          type="button"
          class="rounded p-1 text-muted-foreground hover:bg-overlay-3 hover:text-foreground disabled:opacity-30"
          :disabled="index === 0"
          :title="t('automation.builder.moveUp')"
          @click.stop="emit('action', 'up')"
        >
          <ArrowUp class="size-3" />
        </button>
        <button
          type="button"
          class="rounded p-1 text-muted-foreground hover:bg-overlay-3 hover:text-foreground disabled:opacity-30"
          :disabled="index === total - 1"
          :title="t('automation.builder.moveDown')"
          @click.stop="emit('action', 'down')"
        >
          <ArrowDown class="size-3" />
        </button>
        <button
          type="button"
          class="rounded p-1 text-muted-foreground hover:bg-overlay-3 hover:text-foreground"
          :title="t('automation.builder.duplicateStep')"
          @click.stop="emit('action', 'duplicate')"
        >
          <Copy class="size-3" />
        </button>
        <button
          type="button"
          class="rounded p-1 text-muted-foreground hover:bg-error/10 hover:text-error"
          :title="t('automation.builder.deleteStep')"
          @click.stop="emit('action', 'delete')"
        >
          <Trash2 class="size-3" />
        </button>
      </span>
    </div>
    <div
      v-if="step.action === 'if'"
      class="mt-0.5 space-y-1.5 border-t border-hairline/70 px-2 pb-2 pt-2"
      @click.stop
      @dragover.stop
    >
      <StepList
        :list-id="`if:${step.uid}:then`"
        :steps="step.thenSteps"
        :selected-step-uid="selectedStepUid"
        :label="t('automation.builder.thenSteps')"
        compact
        @select-step="(uid) => emit('select-step', uid)"
        @focus-list="(listId) => emit('focus-list', listId)"
        @drop="(payload) => emit('drop', payload)"
        @step-action="(payload) => emit('step-action', payload)"
      />
      <StepList
        :list-id="`if:${step.uid}:else`"
        :steps="step.elseSteps"
        :selected-step-uid="selectedStepUid"
        :label="t('automation.builder.elseSteps')"
        compact
        @select-step="(uid) => emit('select-step', uid)"
        @focus-list="(listId) => emit('focus-list', listId)"
        @drop="(payload) => emit('drop', payload)"
        @step-action="(payload) => emit('step-action', payload)"
      />
    </div>
  </div>
</template>
