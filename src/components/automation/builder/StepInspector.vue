<script setup lang="ts">
import { Plus, Trash2 } from "@lucide/vue";
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import VariablePicker from "@/components/automation/builder/VariablePicker.vue";
import type { FactRowDraft, StepDraft } from "@/types/automation";

const props = withDefaults(defineProps<{ step: StepDraft | null; delims?: string }>(), {
  delims: "dollar",
});
const emit = defineEmits<{ (event: "update", patch: Partial<StepDraft>): void }>();

const { t } = useI18n();

const inputClass =
  "h-8 w-full rounded-md border border-hairline-strong bg-well px-2 text-[11px] outline-none transition-colors focus:border-signal/40";
const areaClass =
  "scrollbar-thin w-full resize-y rounded-md border border-hairline-strong bg-well px-2 py-1.5 font-mono text-[11px] outline-none transition-colors focus:border-signal/40";

const actionLabel = computed(() =>
  props.step ? t(`automation.builder.actions.${props.step.action}`) : "",
);

function set<K extends keyof StepDraft>(key: K, value: StepDraft[K]): void {
  emit("update", { [key]: value } as Partial<StepDraft>);
}

function textValue(event: Event): string {
  return (event.target as HTMLInputElement | HTMLTextAreaElement).value;
}

function checkedValue(event: Event): boolean {
  return (event.target as HTMLInputElement).checked;
}

function updateFact(index: number, patch: Partial<FactRowDraft>): void {
  if (!props.step) return;
  const rows = props.step.factRows.map((row, rowIndex) =>
    rowIndex === index ? { ...row, ...patch } : row,
  );
  emit("update", { factRows: rows });
}

function addFact(): void {
  if (!props.step) return;
  emit("update", {
    factRows: [...props.step.factRows, { key: "", type: "string", value: "" }],
  });
}

function removeFact(index: number): void {
  if (!props.step) return;
  emit("update", { factRows: props.step.factRows.filter((_, rowIndex) => rowIndex !== index) });
}

const waitModeOptions = computed(() => [
  { value: "file" as const, label: t("automation.builder.waitModes.file") },
  { value: "process" as const, label: t("automation.builder.waitModes.process") },
  { value: "command" as const, label: t("automation.builder.waitModes.command") },
  { value: "job" as const, label: t("automation.builder.waitModes.job") },
]);
const waitStateOptions = computed(() => [
  { value: "" as const, label: t("automation.builder.stateOptions.default") },
  { value: "present" as const, label: t("automation.builder.stateOptions.present") },
  { value: "absent" as const, label: t("automation.builder.stateOptions.absent") },
]);
const lineStateOptions = computed(() => [
  { value: "present" as const, label: t("automation.builder.lineStateOptions.present") },
  { value: "absent" as const, label: t("automation.builder.lineStateOptions.absent") },
]);
</script>

<template>
  <aside
    class="flex h-full min-h-0 w-[318px] shrink-0 flex-col border-l border-hairline bg-overlay-1"
  >
    <header
      class="flex h-[44px] shrink-0 items-center justify-between border-b border-hairline px-3"
    >
      <span class="text-[11px] font-semibold">{{ t("automation.builder.inspectorTitle") }}</span>
      <span
        v-if="step"
        class="rounded border border-signal/25 bg-signal/10 px-1.5 py-0.5 text-[9.5px] text-signal"
      >
        {{ actionLabel }}
      </span>
    </header>

    <div
      v-if="!step"
      class="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center text-[11px] text-muted-foreground"
    >
      {{ t("automation.builder.inspectorEmpty") }}
    </div>

    <div v-else class="scrollbar-thin min-h-0 flex-1 space-y-3 overflow-y-auto p-3">
      <div class="space-y-1">
        <label class="text-[10px] text-muted-foreground">{{
          t("automation.builder.taskName")
        }}</label>
        <input
          :value="step.name"
          :class="inputClass"
          :placeholder="actionLabel"
          @input="set('name', textValue($event))"
        />
      </div>

      <template v-if="step.action === 'run'">
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">
              {{ t("automation.builder.fields.runCommand") }}
            </label>
            <VariablePicker :delims="delims" />
          </div>
          <textarea
            :value="step.run"
            rows="5"
            :class="areaClass"
            placeholder="echo hello"
            @input="set('run', textValue($event))"
          />
        </div>
        <div class="grid grid-cols-2 gap-2">
          <label class="flex items-center gap-2 text-[10.5px] text-muted-foreground">
            <input
              type="checkbox"
              class="accent-[var(--signal)]"
              :checked="step.background"
              @change="set('background', checkedValue($event))"
            />
            {{ t("automation.builder.fields.background") }}
          </label>
          <label class="flex items-center gap-2 text-[10.5px] text-muted-foreground">
            <input
              type="checkbox"
              class="accent-[var(--signal)]"
              :checked="step.async"
              @change="set('async', checkedValue($event))"
            />
            {{ t("automation.builder.fields.async") }}
          </label>
          <label class="col-span-2 flex items-center gap-2 text-[10.5px] text-muted-foreground">
            <input
              type="checkbox"
              class="accent-[var(--signal)]"
              :checked="step.raw"
              @change="set('raw', checkedValue($event))"
            />
            {{ t("automation.builder.fields.raw") }}
          </label>
        </div>
        <div v-if="step.background" class="space-y-1">
          <label class="text-[10px] text-muted-foreground">{{
            t("automation.builder.fields.job")
          }}</label>
          <input :value="step.job" :class="inputClass" @input="set('job', textValue($event))" />
        </div>
      </template>

      <template v-else-if="step.action === 'upload' || step.action === 'download'">
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.src")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <input
            :value="step.action === 'upload' ? step.uploadSrc : step.downloadSrc"
            :class="inputClass"
            @input="set(step.action === 'upload' ? 'uploadSrc' : 'downloadSrc', textValue($event))"
          />
        </div>
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.dst")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <input
            :value="step.action === 'upload' ? step.uploadDst : step.downloadDst"
            :class="inputClass"
            @input="set(step.action === 'upload' ? 'uploadDst' : 'downloadDst', textValue($event))"
          />
        </div>
      </template>

      <template v-else-if="step.action === 'wait_for'">
        <div class="space-y-1">
          <label class="text-[10px] text-muted-foreground">{{
            t("automation.builder.fields.waitMode")
          }}</label>
          <select
            :value="step.waitMode"
            :class="inputClass"
            @change="
              set('waitMode', ($event.target as HTMLSelectElement).value as StepDraft['waitMode'])
            "
          >
            <option v-for="option in waitModeOptions" :key="option.value" :value="option.value">
              {{ option.label }}
            </option>
          </select>
        </div>
        <template v-if="step.waitMode === 'file'">
          <div class="space-y-1">
            <div class="flex items-center justify-between gap-2">
              <label class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.waitFile")
              }}</label>
              <VariablePicker :delims="delims" />
            </div>
            <input
              :value="step.waitFile"
              :class="inputClass"
              @input="set('waitFile', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <div class="flex items-center justify-between gap-2">
              <label class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.waitContains")
              }}</label>
              <VariablePicker :delims="delims" />
            </div>
            <input
              :value="step.waitContains"
              :class="inputClass"
              @input="set('waitContains', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <div class="flex items-center justify-between gap-2">
              <label class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.waitContainsAny")
              }}</label>
              <VariablePicker :delims="delims" />
            </div>
            <textarea
              :value="step.waitContainsAny"
              rows="2"
              :class="areaClass"
              @input="set('waitContainsAny', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <div class="flex items-center justify-between gap-2">
              <label class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.waitRegex")
              }}</label>
              <VariablePicker :delims="delims" />
            </div>
            <input
              :value="step.waitRegex"
              :class="inputClass"
              @input="set('waitRegex', textValue($event))"
            />
          </div>
        </template>
        <template v-else-if="step.waitMode === 'process'">
          <div class="space-y-1">
            <div class="flex items-center justify-between gap-2">
              <label class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.waitProcess")
              }}</label>
              <VariablePicker :delims="delims" />
            </div>
            <input
              :value="step.waitProcess"
              :class="inputClass"
              @input="set('waitProcess', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.waitState")
            }}</label>
            <select
              :value="step.waitState"
              :class="inputClass"
              @change="
                set(
                  'waitState',
                  ($event.target as HTMLSelectElement).value as StepDraft['waitState'],
                )
              "
            >
              <option v-for="option in waitStateOptions" :key="option.value" :value="option.value">
                {{ option.label }}
              </option>
            </select>
          </div>
        </template>
        <template v-else-if="step.waitMode === 'command'">
          <div class="space-y-1">
            <div class="flex items-center justify-between gap-2">
              <label class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.waitCommand")
              }}</label>
              <VariablePicker :delims="delims" />
            </div>
            <input
              :value="step.waitCommand"
              :class="inputClass"
              @input="set('waitCommand', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.waitExpectRc")
            }}</label>
            <input
              :value="step.waitExpectRc"
              :class="inputClass"
              @input="set('waitExpectRc', textValue($event))"
            />
          </div>
        </template>
        <template v-else>
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.waitJob")
            }}</label>
            <input
              :value="step.waitJob"
              :class="inputClass"
              @input="set('waitJob', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.waitState")
            }}</label>
            <select
              :value="step.waitState"
              :class="inputClass"
              @change="
                set(
                  'waitState',
                  ($event.target as HTMLSelectElement).value as StepDraft['waitState'],
                )
              "
            >
              <option v-for="option in waitStateOptions" :key="option.value" :value="option.value">
                {{ option.label }}
              </option>
            </select>
          </div>
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.waitExpectRc")
            }}</label>
            <input
              :value="step.waitExpectRc"
              :class="inputClass"
              @input="set('waitExpectRc', textValue($event))"
            />
          </div>
        </template>
        <div class="grid grid-cols-2 gap-2">
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.waitTimeout")
            }}</label>
            <input
              :value="step.waitTimeout"
              :class="inputClass"
              @input="set('waitTimeout', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.waitInterval")
            }}</label>
            <input
              :value="step.waitInterval"
              :class="inputClass"
              @input="set('waitInterval', textValue($event))"
            />
          </div>
        </div>
      </template>

      <template v-else-if="step.action === 'kill_process'">
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.killPattern")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <input
            :value="step.killPattern"
            :class="inputClass"
            @input="set('killPattern', textValue($event))"
          />
        </div>
        <div class="space-y-1">
          <label class="text-[10px] text-muted-foreground">{{
            t("automation.builder.fields.killSignal")
          }}</label>
          <input
            :value="step.killSignal"
            :class="inputClass"
            @input="set('killSignal', textValue($event))"
          />
        </div>
      </template>

      <template v-else-if="step.action === 'template'">
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.templateSrc")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <input
            :value="step.templateSrc"
            :class="inputClass"
            @input="set('templateSrc', textValue($event))"
          />
        </div>
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.templateContent")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <textarea
            :value="step.templateContent"
            rows="4"
            :class="areaClass"
            @input="set('templateContent', textValue($event))"
          />
        </div>
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.templateDst")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <input
            :value="step.templateDst"
            :class="inputClass"
            @input="set('templateDst', textValue($event))"
          />
        </div>
        <div class="grid grid-cols-2 gap-2">
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.owner")
            }}</label>
            <input
              :value="step.templateOwner"
              :class="inputClass"
              @input="set('templateOwner', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.group")
            }}</label>
            <input
              :value="step.templateGroup"
              :class="inputClass"
              @input="set('templateGroup', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.mode")
            }}</label>
            <input
              :value="step.templateMode"
              :class="inputClass"
              @input="set('templateMode', textValue($event))"
            />
          </div>
          <div class="flex items-end pb-1.5">
            <label class="flex items-center gap-2 text-[10.5px] text-muted-foreground">
              <input
                type="checkbox"
                class="accent-[var(--signal)]"
                :checked="step.templateBackup"
                @change="set('templateBackup', checkedValue($event))"
              />
              {{ t("automation.builder.fields.templateBackup") }}
            </label>
          </div>
        </div>
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.templateValidate")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <input
            :value="step.templateValidate"
            :class="inputClass"
            @input="set('templateValidate', textValue($event))"
          />
        </div>
      </template>

      <template v-else-if="step.action === 'lineinfile'">
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.linePath")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <input
            :value="step.linePath"
            :class="inputClass"
            @input="set('linePath', textValue($event))"
          />
        </div>
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.lineLine")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <input
            :value="step.lineLine"
            :class="inputClass"
            @input="set('lineLine', textValue($event))"
          />
        </div>
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.lineRegexp")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <input
            :value="step.lineRegexp"
            :class="inputClass"
            @input="set('lineRegexp', textValue($event))"
          />
        </div>
        <div class="grid grid-cols-2 gap-2">
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.lineState")
            }}</label>
            <select
              :value="step.lineState"
              :class="inputClass"
              @change="
                set(
                  'lineState',
                  ($event.target as HTMLSelectElement).value as StepDraft['lineState'],
                )
              "
            >
              <option v-for="option in lineStateOptions" :key="option.value" :value="option.value">
                {{ option.label }}
              </option>
            </select>
          </div>
          <div class="space-y-1">
            <div class="flex items-center justify-between gap-2">
              <label class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.lineInsertAfter")
              }}</label>
              <VariablePicker :delims="delims" />
            </div>
            <input
              :value="step.lineInsertAfter"
              :class="inputClass"
              @input="set('lineInsertAfter', textValue($event))"
            />
          </div>
        </div>
        <div class="flex flex-wrap gap-3 text-[10.5px] text-muted-foreground">
          <label class="flex items-center gap-2">
            <input
              type="checkbox"
              class="accent-[var(--signal)]"
              :checked="step.lineCreate"
              @change="set('lineCreate', checkedValue($event))"
            />
            {{ t("automation.builder.fields.lineCreate") }}
          </label>
          <label class="flex items-center gap-2">
            <input
              type="checkbox"
              class="accent-[var(--signal)]"
              :checked="step.lineBackup"
              @change="set('lineBackup', checkedValue($event))"
            />
            {{ t("automation.builder.fields.lineBackup") }}
          </label>
        </div>
        <div class="grid grid-cols-3 gap-2">
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.owner")
            }}</label>
            <input
              :value="step.lineOwner"
              :class="inputClass"
              @input="set('lineOwner', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.group")
            }}</label>
            <input
              :value="step.lineGroup"
              :class="inputClass"
              @input="set('lineGroup', textValue($event))"
            />
          </div>
          <div class="space-y-1">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.mode")
            }}</label>
            <input
              :value="step.lineMode"
              :class="inputClass"
              @input="set('lineMode', textValue($event))"
            />
          </div>
        </div>
      </template>

      <template v-else-if="step.action === 'set_fact'">
        <div class="space-y-1.5">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.factRows")
            }}</label>
            <VariablePicker :delims="delims" />
          </div>
          <div
            v-for="(row, index) in step.factRows"
            :key="index"
            class="grid grid-cols-[1fr_74px_1fr_24px] items-center gap-1"
          >
            <input
              :value="row.key"
              :class="inputClass"
              :placeholder="t('automation.builder.fields.factKey')"
              @input="updateFact(index, { key: textValue($event) })"
            />
            <select
              :value="row.type"
              :class="inputClass"
              @change="
                updateFact(index, {
                  type: ($event.target as HTMLSelectElement).value as FactRowDraft['type'],
                })
              "
            >
              <option value="string">{{ t("automation.builder.paramTypeString") }}</option>
              <option value="number">{{ t("automation.builder.paramTypeNumber") }}</option>
              <option value="boolean">{{ t("automation.builder.paramTypeBoolean") }}</option>
            </select>
            <input
              :value="row.value"
              :class="inputClass"
              :placeholder="t('automation.builder.fields.factValue')"
              @input="updateFact(index, { value: textValue($event) })"
            />
            <button
              type="button"
              class="flex size-6 items-center justify-center rounded text-muted-foreground hover:bg-error/10 hover:text-error"
              @click="removeFact(index)"
            >
              <Trash2 class="size-3" />
            </button>
          </div>
          <button
            type="button"
            class="flex h-7 w-full items-center justify-center gap-1 rounded border border-dashed border-hairline text-[10px] text-muted-foreground hover:border-hairline-strong hover:text-foreground"
            @click="addFact"
          >
            <Plus class="size-3" />
            {{ t("automation.builder.addFactRow") }}
          </button>
        </div>
      </template>

      <template v-else-if="step.action === 'assert'">
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.assertThat")
            }}</label>
            <VariablePicker mode="expr" />
          </div>
          <input
            :value="step.assertThat"
            :class="inputClass"
            @input="set('assertThat', textValue($event))"
          />
        </div>
        <div class="space-y-1">
          <label class="text-[10px] text-muted-foreground">{{
            t("automation.builder.fields.assertFailMsg")
          }}</label>
          <input
            :value="step.assertFailMsg"
            :class="inputClass"
            @input="set('assertFailMsg', textValue($event))"
          />
        </div>
      </template>

      <template v-else-if="step.action === 'if'">
        <div class="space-y-1">
          <div class="flex items-center justify-between gap-2">
            <label class="text-[10px] text-muted-foreground">
              {{ t("automation.builder.fields.ifExpr") }}
            </label>
            <VariablePicker mode="expr" />
          </div>
          <textarea
            :value="step.ifExpr"
            rows="3"
            :class="areaClass"
            placeholder="env == 'dev'"
            @input="set('ifExpr', textValue($event))"
          />
          <p class="text-[10px] leading-relaxed text-muted-foreground">
            {{ t("automation.builder.fields.ifHint") }}
          </p>
        </div>
      </template>

      <p
        v-else
        class="rounded-lg border border-hairline bg-well px-2.5 py-2 text-[10.5px] text-muted-foreground"
      >
        {{ actionLabel }}
      </p>

      <details
        v-if="step.action !== 'if'"
        class="rounded-lg border border-hairline bg-well/60 px-2.5 py-2"
        open
      >
        <summary class="cursor-pointer text-[10.5px] font-medium text-muted-foreground">
          {{ t("automation.builder.modifiers") }}
        </summary>
        <div class="mt-2 space-y-2.5">
          <div class="grid grid-cols-2 gap-2">
            <label class="space-y-1">
              <span class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.register")
              }}</span>
              <input
                :value="step.register"
                :class="inputClass"
                @input="set('register', textValue($event))"
              />
            </label>
            <label class="space-y-1">
              <span class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.cwd")
              }}</span>
              <input :value="step.cwd" :class="inputClass" @input="set('cwd', textValue($event))" />
            </label>
          </div>
          <div class="flex flex-wrap gap-3 text-[10.5px] text-muted-foreground">
            <label class="flex items-center gap-2">
              <input
                type="checkbox"
                class="accent-[var(--signal)]"
                :checked="step.become"
                @change="set('become', checkedValue($event))"
              />
              {{ t("automation.builder.fields.become") }}
            </label>
            <label class="flex items-center gap-2">
              <input
                type="checkbox"
                class="accent-[var(--signal)]"
                :checked="step.ignoreErrors"
                @change="set('ignoreErrors', checkedValue($event))"
              />
              {{ t("automation.builder.fields.ignoreErrors") }}
            </label>
          </div>
          <div class="grid grid-cols-2 gap-2">
            <label class="space-y-1">
              <span
                class="flex items-center justify-between gap-2 text-[10px] text-muted-foreground"
              >
                <span>{{ t("automation.builder.fields.creates") }}</span>
                <VariablePicker :delims="delims" />
              </span>
              <input
                :value="step.creates"
                :class="inputClass"
                @input="set('creates', textValue($event))"
              />
            </label>
            <label class="space-y-1">
              <span
                class="flex items-center justify-between gap-2 text-[10px] text-muted-foreground"
              >
                <span>{{ t("automation.builder.fields.removes") }}</span>
                <VariablePicker :delims="delims" />
              </span>
              <input
                :value="step.removes"
                :class="inputClass"
                @input="set('removes', textValue($event))"
              />
            </label>
          </div>
          <div class="grid grid-cols-3 gap-2">
            <label class="space-y-1">
              <span class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.retries")
              }}</span>
              <input
                :value="step.retries"
                type="number"
                min="0"
                :class="inputClass"
                @input="set('retries', textValue($event))"
              />
            </label>
            <label class="space-y-1">
              <span class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.retryDelay")
              }}</span>
              <input
                :value="step.retryDelay"
                type="number"
                min="0"
                :class="inputClass"
                @input="set('retryDelay', textValue($event))"
              />
            </label>
            <label class="space-y-1">
              <span class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.timeout")
              }}</span>
              <input
                :value="step.timeout"
                type="number"
                min="0"
                :class="inputClass"
                @input="set('timeout', textValue($event))"
              />
            </label>
          </div>
          <label class="block space-y-1">
            <span class="flex items-center justify-between gap-2 text-[10px] text-muted-foreground">
              <span>{{ t("automation.builder.fields.until") }}</span>
              <VariablePicker mode="expr" />
            </span>
            <input
              :value="step.until"
              :class="inputClass"
              @input="set('until', textValue($event))"
            />
          </label>
          <label class="block space-y-1">
            <span class="flex items-center justify-between gap-2 text-[10px] text-muted-foreground">
              <span>{{ t("automation.builder.fields.changedWhen") }}</span>
              <VariablePicker mode="expr" />
            </span>
            <input
              :value="step.changedWhen"
              :class="inputClass"
              @input="set('changedWhen', textValue($event))"
            />
          </label>
          <label class="block space-y-1">
            <span class="flex items-center justify-between gap-2 text-[10px] text-muted-foreground">
              <span>{{ t("automation.builder.fields.failedWhen") }}</span>
              <VariablePicker mode="expr" />
            </span>
            <input
              :value="step.failedWhen"
              :class="inputClass"
              @input="set('failedWhen', textValue($event))"
            />
          </label>
          <div class="grid grid-cols-2 gap-2">
            <label class="space-y-1">
              <span class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.loopMode")
              }}</span>
              <select
                :value="step.loopMode"
                :class="inputClass"
                @change="
                  set(
                    'loopMode',
                    ($event.target as HTMLSelectElement).value as StepDraft['loopMode'],
                  )
                "
              >
                <option value="none">{{ t("automation.builder.fields.loopNone") }}</option>
                <option value="expr">{{ t("automation.builder.fields.loopExpr") }}</option>
                <option value="list">{{ t("automation.builder.fields.loopList") }}</option>
              </select>
            </label>
            <label class="space-y-1">
              <span class="text-[10px] text-muted-foreground">{{
                t("automation.builder.fields.loopVar")
              }}</span>
              <input
                :value="step.loopVar"
                :class="inputClass"
                @input="set('loopVar', textValue($event))"
              />
            </label>
          </div>
          <label v-if="step.loopMode === 'expr'" class="block space-y-1">
            <span class="flex items-center justify-between gap-2 text-[10px] text-muted-foreground">
              <span>{{ t("automation.builder.fields.loopExpr") }}</span>
              <VariablePicker mode="expr" />
            </span>
            <input
              :value="step.loopExpr"
              :class="inputClass"
              @input="set('loopExpr', textValue($event))"
            />
          </label>
          <label v-else-if="step.loopMode === 'list'" class="block space-y-1">
            <span class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.loopList")
            }}</span>
            <textarea
              :value="step.loopList"
              rows="2"
              :class="areaClass"
              @input="set('loopList', textValue($event))"
            />
          </label>
          <label class="block space-y-1">
            <span class="text-[10px] text-muted-foreground">{{
              t("automation.builder.fields.notify")
            }}</span>
            <input
              :value="step.notify"
              :class="inputClass"
              @input="set('notify', textValue($event))"
            />
          </label>
        </div>
      </details>
    </div>
  </aside>
</template>
