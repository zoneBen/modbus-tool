<script setup lang="ts">
import { ArrowDown, ArrowUp, GripVertical, Trash2 } from "@lucide/vue";
import { ref } from "vue";
import { useI18n } from "vue-i18n";
import StepList from "@/components/automation/builder/StepList.vue";
import VariablePicker from "@/components/automation/builder/VariablePicker.vue";
import type { TaskDraft } from "@/types/automation";

const props = withDefaults(
  defineProps<{
    task: TaskDraft;
    index: number;
    total: number;
    selected: boolean;
    selectedStepUid?: string | null;
    delims?: string;
  }>(),
  { delims: "dollar" },
);
const emit = defineEmits<{
  (event: "update-task", patch: Partial<TaskDraft>): void;
  (event: "delete-task"): void;
  (event: "move-task", direction: -1 | 1): void;
  (event: "select-task"): void;
  (event: "select-step", uid: string): void;
  (event: "focus-list", listId: string): void;
  (event: "drop", payload: { listId: string; index: number; data: unknown }): void;
  (
    event: "step-action",
    payload: { listId: string; uid: string; action: "up" | "down" | "duplicate" | "delete" },
  ): void;
  (event: "task-drop-before", data: unknown): void;
}>();

const { t } = useI18n();
const dragOver = ref(false);
const DRAG_MIME = "application/x-automation";

const modeOptions = [
  { value: "steps" as const, label: t("automation.builder.modeSteps") },
  { value: "condition" as const, label: t("automation.builder.modeCondition") },
  { value: "run" as const, label: t("automation.builder.modeRun") },
];

function text(field: keyof TaskDraft, value: string): void {
  emit("update-task", { [field]: value } as Partial<TaskDraft>);
}

function setMode(value: string): void {
  emit("update-task", { mode: value as TaskDraft["mode"] });
}

function onDragStart(event: DragEvent): void {
  if (!event.dataTransfer) return;
  event.dataTransfer.setData(DRAG_MIME, JSON.stringify({ kind: "task", uid: props.task.uid }));
  event.dataTransfer.effectAllowed = "move";
}

function onDragOver(event: DragEvent): void {
  event.preventDefault();
  dragOver.value = true;
}

function onDrop(event: DragEvent): void {
  event.preventDefault();
  event.stopPropagation();
  dragOver.value = false;
  const raw = event.dataTransfer?.getData(DRAG_MIME);
  if (!raw) return;
  try {
    emit("task-drop-before", JSON.parse(raw));
  } catch {
    // ignore invalid payload
  }
}
</script>

<template>
  <article
    class="rounded-xl border bg-well-soft transition-all"
    :data-task-uid="task.uid"
    :class="[
      selected
        ? 'border-signal/40 shadow-sm shadow-signal/10'
        : 'border-hairline hover:border-hairline-strong',
      dragOver ? 'ring-2 ring-signal/35' : '',
    ]"
    @click="emit('select-task')"
    @dragover="onDragOver"
    @dragleave.self="dragOver = false"
    @drop="onDrop"
  >
    <header class="flex items-start gap-2 border-b border-hairline px-3 py-2">
      <span
        class="mt-1 cursor-grab text-muted-foreground/60 hover:text-muted-foreground"
        draggable="true"
        @dragstart="onDragStart"
      >
        <GripVertical class="size-4" />
      </span>
      <div class="min-w-0 flex-1 space-y-1.5">
        <input
          :value="task.name"
          class="h-7 w-full rounded-md border border-transparent bg-transparent px-1.5 text-[12px] font-semibold outline-none transition-colors focus:border-hairline-strong focus:bg-well"
          :placeholder="t('automation.builder.taskName')"
          @input="text('name', ($event.target as HTMLInputElement).value)"
        />
        <div class="flex flex-wrap items-center gap-1.5 text-[10px] text-muted-foreground">
          <select
            :value="task.mode"
            class="h-6 rounded border border-hairline bg-well px-1.5 text-[10px] text-foreground outline-none"
            @change="setMode(($event.target as HTMLSelectElement).value)"
          >
            <option v-for="option in modeOptions" :key="option.value" :value="option.value">
              {{ option.label }}
            </option>
          </select>
          <span v-if="task.mode === 'steps'" class="numeric">{{ task.steps.length }} step(s)</span>
          <span v-else-if="task.mode === 'condition'" class="numeric">
            then {{ task.thenSteps.length }} / else {{ task.elseSteps.length }}
          </span>
          <span v-else class="font-mono">run</span>
        </div>
      </div>
      <div class="flex shrink-0 items-center gap-0.5">
        <button
          type="button"
          class="rounded p-1 text-muted-foreground hover:bg-overlay-3 hover:text-foreground disabled:opacity-30"
          :disabled="index === 0"
          :title="t('automation.builder.moveUp')"
          @click.stop="emit('move-task', -1)"
        >
          <ArrowUp class="size-3.5" />
        </button>
        <button
          type="button"
          class="rounded p-1 text-muted-foreground hover:bg-overlay-3 hover:text-foreground disabled:opacity-30"
          :disabled="index === total - 1"
          :title="t('automation.builder.moveDown')"
          @click.stop="emit('move-task', 1)"
        >
          <ArrowDown class="size-3.5" />
        </button>
        <button
          type="button"
          class="rounded p-1 text-muted-foreground hover:bg-error/10 hover:text-error"
          :title="t('automation.builder.deleteTask')"
          @click.stop="emit('delete-task')"
        >
          <Trash2 class="size-3.5" />
        </button>
      </div>
    </header>

    <div class="space-y-2.5 p-3">
      <template v-if="task.mode === 'condition'">
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.condition")
            }}</label>
            <VariablePicker mode="expr" />
          </div>
          <input
            :value="task.condition"
            class="h-8 w-full rounded-md border border-hairline-strong bg-well px-2 font-mono text-[11px] outline-none focus:border-signal/40"
            placeholder="env == 'dev'"
            @input="text('condition', ($event.target as HTMLInputElement).value)"
            @click.stop
          />
        </div>
        <div class="grid gap-2.5 lg:grid-cols-2">
          <StepList
            :list-id="`task:${task.uid}:then`"
            :steps="task.thenSteps"
            :selected-step-uid="selectedStepUid"
            :label="t('automation.builder.thenSteps')"
            @select-step="(uid) => emit('select-step', uid)"
            @focus-list="(listId) => emit('focus-list', listId)"
            @drop="(payload) => emit('drop', payload)"
            @step-action="(payload) => emit('step-action', payload)"
          />
          <StepList
            :list-id="`task:${task.uid}:else`"
            :steps="task.elseSteps"
            :selected-step-uid="selectedStepUid"
            :label="t('automation.builder.elseSteps')"
            @select-step="(uid) => emit('select-step', uid)"
            @focus-list="(listId) => emit('focus-list', listId)"
            @drop="(payload) => emit('drop', payload)"
            @step-action="(payload) => emit('step-action', payload)"
          />
        </div>
      </template>

      <template v-else-if="task.mode === 'steps'">
        <StepList
          :list-id="`task:${task.uid}:steps`"
          :steps="task.steps"
          :selected-step-uid="selectedStepUid"
          :label="t('automation.builder.steps')"
          @select-step="(uid) => emit('select-step', uid)"
          @focus-list="(listId) => emit('focus-list', listId)"
          @drop="(payload) => emit('drop', payload)"
          @step-action="(payload) => emit('step-action', payload)"
        />
      </template>

      <template v-else>
        <div class="flex items-center justify-between gap-2">
          <span class="text-[10px] text-muted-foreground">{{
            t("automation.builder.fields.runCommand")
          }}</span>
          <VariablePicker :delims="delims" />
        </div>
        <textarea
          :value="task.run"
          rows="3"
          class="scrollbar-thin w-full resize-y rounded-md border border-hairline-strong bg-well px-2 py-1.5 font-mono text-[11px] outline-none focus:border-signal/40"
          placeholder="echo hello"
          @input="text('run', ($event.target as HTMLTextAreaElement).value)"
          @click.stop
        />
        <label class="flex items-center gap-2 text-[10.5px] text-muted-foreground">
          <input
            type="checkbox"
            class="accent-[var(--signal)]"
            :checked="task.raw"
            @change="emit('update-task', { raw: ($event.target as HTMLInputElement).checked })"
          />
          {{ t("automation.builder.raw") }}
        </label>
      </template>

      <details class="rounded-lg border border-hairline bg-well/60 px-2.5 py-2" @click.stop>
        <summary class="cursor-pointer text-[10.5px] font-medium text-muted-foreground">
          {{ t("automation.builder.modifiers") }}
        </summary>
        <div class="mt-2 grid grid-cols-2 gap-2">
          <label class="col-span-2 space-y-1">
            <span class="text-[10px] text-muted-foreground">{{
              t("automation.builder.tags")
            }}</span>
            <input
              :value="task.tags"
              class="h-7 w-full rounded border border-hairline bg-well px-2 text-[10.5px] outline-none"
              placeholder="prepare, deploy"
              @input="text('tags', ($event.target as HTMLInputElement).value)"
            />
          </label>
          <label class="col-span-2 space-y-1">
            <span class="text-[10px] text-muted-foreground">{{
              t("automation.builder.notify")
            }}</span>
            <input
              :value="task.notify"
              class="h-7 w-full rounded border border-hairline bg-well px-2 text-[10.5px] outline-none"
              placeholder="restart-service"
              @input="text('notify', ($event.target as HTMLInputElement).value)"
            />
          </label>
          <label class="space-y-1">
            <span class="text-[10px] text-muted-foreground">{{
              t("automation.builder.serial")
            }}</span>
            <input
              :value="task.serial"
              type="number"
              min="0"
              class="numeric h-7 w-full rounded border border-hairline bg-well px-2 text-[10.5px] outline-none"
              @input="text('serial', ($event.target as HTMLInputElement).value)"
            />
          </label>
          <div class="flex flex-col justify-end gap-1 text-[10.5px] text-muted-foreground">
            <label class="flex items-center gap-2">
              <input
                type="checkbox"
                class="accent-[var(--signal)]"
                :checked="task.become"
                @change="
                  emit('update-task', { become: ($event.target as HTMLInputElement).checked })
                "
              />
              {{ t("automation.builder.become") }}
            </label>
          </div>
          <div class="col-span-2">
            <StepList
              :list-id="`task:${task.uid}:onFailure`"
              :steps="task.onFailure"
              :selected-step-uid="selectedStepUid"
              :label="t('automation.builder.onFailure')"
              compact
              @select-step="(uid) => emit('select-step', uid)"
              @focus-list="(listId) => emit('focus-list', listId)"
              @drop="(payload) => emit('drop', payload)"
              @step-action="(payload) => emit('step-action', payload)"
            />
          </div>
        </div>
      </details>
    </div>
  </article>
</template>
