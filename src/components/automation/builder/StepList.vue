<script setup lang="ts">
import { Plus } from "@lucide/vue";
import { ref } from "vue";
import { useI18n } from "vue-i18n";
import StepCard from "@/components/automation/builder/StepCard.vue";
import type { StepDraft } from "@/types/automation";

const props = defineProps<{
  listId: string;
  steps: StepDraft[];
  selectedStepUid?: string | null;
  label?: string;
  compact?: boolean;
}>();
const emit = defineEmits<{
  (event: "select-step", uid: string): void;
  (event: "focus-list", listId: string): void;
  (event: "drop", payload: { listId: string; index: number; data: unknown }): void;
  (
    event: "step-action",
    payload: { listId: string; uid: string; action: "up" | "down" | "duplicate" | "delete" },
  ): void;
}>();

const { t } = useI18n();
const dragOver = ref(false);
const DRAG_MIME = "application/x-automation";

function parsePayload(event: DragEvent): unknown {
  const raw = event.dataTransfer?.getData(DRAG_MIME);
  if (!raw) return null;
  try {
    return JSON.parse(raw);
  } catch {
    return null;
  }
}

function onDragOver(event: DragEvent): void {
  event.preventDefault();
  if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
  dragOver.value = true;
}

function onDropEnd(event: DragEvent): void {
  event.preventDefault();
  event.stopPropagation();
  dragOver.value = false;
  const data = parsePayload(event);
  if (data) emit("drop", { listId: props.listId, index: props.steps.length, data });
}

function onDropAt(index: number, data: unknown): void {
  emit("drop", { listId: props.listId, index, data });
}
</script>

<template>
  <div
    class="rounded-lg border border-dashed p-1.5 transition-colors"
    :class="dragOver ? 'border-signal/50 bg-signal/5' : 'border-hairline bg-well-soft/40'"
    @click.stop="emit('focus-list', listId)"
    @dragover="onDragOver"
    @dragleave.self="dragOver = false"
    @drop="onDropEnd"
  >
    <div v-if="label" class="mb-1 flex items-center justify-between px-0.5">
      <span class="text-[10px] font-medium text-muted-foreground">{{ label }}</span>
      <span class="numeric text-[9.5px] text-muted-foreground/70">{{ steps.length }}</span>
    </div>
    <div class="space-y-1.5">
      <StepCard
        v-for="(step, index) in steps"
        :key="step.uid"
        :step="step"
        :selected="selectedStepUid === step.uid"
        :index="index"
        :total="steps.length"
        :selected-step-uid="selectedStepUid"
        @select="emit('select-step', step.uid)"
        @action="(action) => emit('step-action', { listId, uid: step.uid, action })"
        @drop-before="(data) => onDropAt(index, data)"
        @select-step="(uid) => emit('select-step', uid)"
        @focus-list="(id) => emit('focus-list', id)"
        @drop="(payload) => emit('drop', payload)"
        @step-action="(payload) => emit('step-action', payload)"
      />
    </div>
    <div
      class="mt-1 flex min-h-[28px] items-center justify-center gap-1 rounded-md border border-dashed border-transparent px-2 text-[9.5px] text-muted-foreground/70 transition-colors"
      :class="dragOver ? 'border-signal/35 text-signal' : ''"
      @dragover="onDragOver"
      @drop="onDropEnd"
    >
      <Plus v-if="!compact" class="size-3" />
      {{ t("automation.builder.selectStepHint") }}
    </div>
  </div>
</template>
