<script setup lang="ts">
import { Plus, Trash2 } from "@lucide/vue";
import { reactive, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import VariablePicker from "@/components/automation/builder/VariablePicker.vue";
import { clonePlain } from "@/lib/plain-clone";
import type { CommandParam, PackageInfo, TaskCommand } from "@/types/automation";

const open = defineModel<boolean>("open", { default: false });
const props = defineProps<{
  info: PackageInfo;
  commands: TaskCommand[];
  infoText: string;
  version: string;
  delims?: string;
}>();
const emit = defineEmits<{
  (
    event: "apply",
    payload: { info: PackageInfo; commands: TaskCommand[]; infoText: string; version: string },
  ): void;
}>();

const { t } = useI18n();
const error = ref<string | null>(null);
const draft = reactive({
  info: {
    id: "",
    taskCode: "",
    name: "",
    author: "",
    downloadUrl: "",
    taskType: "",
    version: "",
    description: "",
  } as PackageInfo,
  commands: [] as TaskCommand[],
  infoText: "",
  version: "",
});

const inputClass =
  "h-8 w-full rounded-md border border-hairline-strong bg-well px-2 text-[11px] outline-none focus:border-signal/40";
const areaClass =
  "scrollbar-thin w-full resize-y rounded-md border border-hairline-strong bg-well px-2 py-1.5 text-[11px] outline-none focus:border-signal/40";

function reset(): void {
  draft.info = { ...props.info };
  draft.commands = clonePlain(props.commands);
  draft.infoText = props.infoText;
  draft.version = props.version;
  error.value = null;
}

watch(
  () => open.value,
  (isOpen) => {
    if (isOpen) reset();
  },
  { immediate: true },
);

const paramTypes = [
  { value: "string", key: "automation.builder.paramTypeString" },
  { value: "number", key: "automation.builder.paramTypeNumber" },
  { value: "boolean", key: "automation.builder.paramTypeBoolean" },
  { value: "enum", key: "automation.builder.paramTypeEnum" },
  { value: "file", key: "automation.builder.paramTypeFile" },
];

function defaultText(param: CommandParam): string {
  if (typeof param.default === "boolean") return param.default ? "true" : "false";
  if (param.default === null || param.default === undefined) return "";
  return String(param.default);
}

function setDefault(param: CommandParam, text: string): void {
  if (param.type === "boolean") {
    param.default = text.trim().toLowerCase() === "true";
  } else if (param.type === "number") {
    const value = Number(text);
    param.default = text.trim() === "" || !Number.isFinite(value) ? text : value;
  } else {
    param.default = text;
  }
}

function addCommand(): void {
  let index = draft.commands.length + 1;
  while (draft.commands.some((command) => command.taskFile === `task-${index}.yaml`)) index += 1;
  draft.commands.push({
    name: `命令 ${index}`,
    taskFile: `task-${index}.yaml`,
    description: "",
    params: [],
  });
}

function removeCommand(index: number): void {
  if (draft.commands.length <= 1) return;
  draft.commands.splice(index, 1);
}

function addParam(command: TaskCommand): void {
  command.params.push({
    name: "参数",
    code: `param_${command.params.length + 1}`,
    type: "string",
    enumValues: "",
    default: "",
    required: false,
    description: "",
  });
}

function removeParam(command: TaskCommand, index: number): void {
  command.params.splice(index, 1);
}

function apply(): void {
  if (!draft.info.taskCode.trim()) {
    error.value = t("automation.tasks.taskCode");
    return;
  }
  if (!draft.info.name.trim()) {
    error.value = t("automation.builder.metaName");
    return;
  }
  const files = new Set<string>();
  for (const command of draft.commands) {
    if (!command.taskFile.trim().endsWith(".yaml") && !command.taskFile.trim().endsWith(".yml")) {
      error.value = `${command.name}: .yaml/.yml`;
      return;
    }
    if (files.has(command.taskFile.trim())) {
      error.value = `${command.taskFile}: duplicate`;
      return;
    }
    files.add(command.taskFile.trim());
  }
  emit("apply", {
    info: { ...draft.info },
    commands: clonePlain(draft.commands),
    infoText: draft.infoText,
    version: draft.version,
  });
  open.value = false;
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="max-h-[88vh] gap-0 overflow-hidden border-hairline-strong bg-[color:var(--glass-strong)] p-0 backdrop-blur-2xl sm:max-w-[760px]"
    >
      <DialogHeader class="border-b border-hairline px-5 py-3.5">
        <DialogTitle class="text-[13.5px]">{{ t("automation.builder.metaTitle") }}</DialogTitle>
        <DialogDescription class="text-[11px] text-muted-foreground">
          {{ t("automation.builder.packageInfo") }}
        </DialogDescription>
      </DialogHeader>

      <div class="scrollbar-thin max-h-[calc(88vh-132px)] space-y-4 overflow-y-auto px-5 py-4">
        <div class="grid grid-cols-2 gap-3">
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground"
              >{{ t("automation.builder.metaCode") }} *</Label
            >
            <Input v-model="draft.info.taskCode" :class="inputClass" />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground"
              >{{ t("automation.builder.metaName") }} *</Label
            >
            <Input v-model="draft.info.name" :class="inputClass" />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.builder.metaAuthor")
            }}</Label>
            <Input v-model="draft.info.author" :class="inputClass" />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.builder.metaType")
            }}</Label>
            <Input
              v-model="draft.info.taskType"
              :class="inputClass"
              placeholder="diagnostic / config"
            />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.builder.metaVersion")
            }}</Label>
            <Input v-model="draft.version" :class="inputClass" placeholder="v1.0" />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.builder.metaId")
            }}</Label>
            <Input v-model="draft.info.id" :class="inputClass" :placeholder="draft.info.taskCode" />
          </div>
          <div class="col-span-2 space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.builder.metaDescription")
            }}</Label>
            <textarea v-model="draft.info.description" rows="2" :class="areaClass" />
          </div>
          <div class="col-span-2 space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.builder.metaInfoText")
            }}</Label>
            <textarea v-model="draft.infoText" rows="3" :class="areaClass" />
          </div>
        </div>

        <div class="space-y-2 border-t border-hairline pt-3">
          <div class="flex items-center justify-between">
            <h3 class="text-[12px] font-semibold">{{ t("automation.builder.commandsTitle") }}</h3>
            <Button variant="outline" size="sm" class="h-7 gap-1 text-[10.5px]" @click="addCommand">
              <Plus class="size-3" />
              {{ t("automation.builder.addCommand") }}
            </Button>
          </div>
          <div class="space-y-2.5">
            <article
              v-for="(command, commandIndex) in draft.commands"
              :key="commandIndex"
              class="rounded-xl border border-hairline bg-well-soft p-3"
            >
              <div class="grid grid-cols-[1fr_1fr_auto] items-end gap-2">
                <div class="space-y-1">
                  <label class="text-[10px] text-muted-foreground">{{
                    t("automation.builder.commandName")
                  }}</label>
                  <Input v-model="command.name" :class="inputClass" />
                </div>
                <div class="space-y-1">
                  <label class="text-[10px] text-muted-foreground">{{
                    t("automation.builder.commandFile")
                  }}</label>
                  <Input v-model="command.taskFile" :class="inputClass" />
                </div>
                <button
                  type="button"
                  class="mb-0.5 flex size-7 items-center justify-center rounded text-muted-foreground hover:bg-error/10 hover:text-error disabled:opacity-30"
                  :disabled="draft.commands.length <= 1"
                  @click="removeCommand(commandIndex)"
                >
                  <Trash2 class="size-3.5" />
                </button>
              </div>
              <div class="mt-2 space-y-1">
                <label class="text-[10px] text-muted-foreground">{{
                  t("automation.builder.commandDescription")
                }}</label>
                <Input v-model="command.description" :class="inputClass" />
              </div>

              <div class="mt-2.5 space-y-1.5 border-t border-hairline pt-2">
                <div class="flex items-center justify-between">
                  <span class="text-[10.5px] font-medium text-muted-foreground">
                    {{ t("automation.builder.commandParams") }}
                  </span>
                  <button
                    type="button"
                    class="flex items-center gap-1 text-[10px] text-signal hover:underline"
                    @click="addParam(command)"
                  >
                    <Plus class="size-3" />
                    {{ t("automation.builder.addParam") }}
                  </button>
                </div>
                <p v-if="!command.params.length" class="text-[10px] text-muted-foreground">
                  {{ t("automation.run.noParams") }}
                </p>
                <div
                  v-for="(param, paramIndex) in command.params"
                  :key="paramIndex"
                  class="rounded-lg border border-hairline bg-well p-2"
                >
                  <div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
                    <div class="space-y-1">
                      <label class="text-[9.5px] text-muted-foreground">{{
                        t("automation.builder.paramName")
                      }}</label>
                      <input v-model="param.name" :class="inputClass" />
                    </div>
                    <div class="space-y-1">
                      <label class="text-[9.5px] text-muted-foreground">{{
                        t("automation.builder.paramCode")
                      }}</label>
                      <input v-model="param.code" :class="inputClass" />
                    </div>
                    <div class="space-y-1">
                      <label class="text-[9.5px] text-muted-foreground">{{
                        t("automation.builder.paramType")
                      }}</label>
                      <select v-model="param.type" :class="inputClass">
                        <option v-for="item in paramTypes" :key="item.value" :value="item.value">
                          {{ t(item.key) }}
                        </option>
                      </select>
                    </div>
                    <div class="space-y-1">
                      <label class="text-[9.5px] text-muted-foreground">{{
                        t("automation.builder.paramDefault")
                      }}</label>
                      <div class="flex items-center gap-1">
                        <input
                          :value="defaultText(param)"
                          :class="inputClass"
                          :placeholder="
                            param.type === 'file' ? t('automation.builder.paramFileDefault') : ''
                          "
                          @input="setDefault(param, ($event.target as HTMLInputElement).value)"
                        />
                        <VariablePicker :delims="delims" />
                        <button
                          type="button"
                          class="flex size-7 shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-error/10 hover:text-error"
                          @click="removeParam(command, paramIndex)"
                        >
                          <Trash2 class="size-3" />
                        </button>
                      </div>
                    </div>
                    <div class="space-y-1 sm:col-span-2">
                      <label class="text-[9.5px] text-muted-foreground">{{
                        t("automation.builder.paramDescription")
                      }}</label>
                      <input v-model="param.description" :class="inputClass" />
                    </div>
                    <div v-if="param.type === 'number'" class="space-y-1">
                      <label class="text-[9.5px] text-muted-foreground">{{
                        t("automation.builder.paramMin")
                      }}</label>
                      <input
                        :value="param.min ?? ''"
                        type="number"
                        :class="inputClass"
                        @input="
                          param.min =
                            ($event.target as HTMLInputElement).value === ''
                              ? undefined
                              : Number(($event.target as HTMLInputElement).value)
                        "
                      />
                    </div>
                    <div v-if="param.type === 'number'" class="space-y-1">
                      <label class="text-[9.5px] text-muted-foreground">{{
                        t("automation.builder.paramMax")
                      }}</label>
                      <input
                        :value="param.max ?? ''"
                        type="number"
                        :class="inputClass"
                        @input="
                          param.max =
                            ($event.target as HTMLInputElement).value === ''
                              ? undefined
                              : Number(($event.target as HTMLInputElement).value)
                        "
                      />
                    </div>
                    <div v-if="param.type === 'enum'" class="space-y-1 sm:col-span-2">
                      <label class="text-[9.5px] text-muted-foreground">{{
                        t("automation.builder.paramEnum")
                      }}</label>
                      <input
                        v-model="param.enumValues"
                        :class="inputClass"
                        placeholder="a:选项A,b:选项B"
                      />
                    </div>
                    <div class="flex items-end pb-1.5">
                      <label class="flex items-center gap-2 text-[10px] text-muted-foreground">
                        <input
                          v-model="param.required"
                          type="checkbox"
                          class="accent-[var(--signal)]"
                        />
                        {{ t("automation.builder.paramRequired") }}
                      </label>
                    </div>
                  </div>
                </div>
              </div>
            </article>
          </div>
        </div>

        <p
          v-if="error"
          class="rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
        >
          {{ error }}
        </p>
      </div>

      <DialogFooter class="border-t border-hairline bg-well-soft px-5 py-3">
        <Button variant="ghost" size="sm" class="h-8 text-[12px]" @click="open = false">
          {{ t("automation.common.cancel") }}
        </Button>
        <Button size="sm" class="h-8 text-[12px]" @click="apply">
          {{ t("automation.common.save") }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>
