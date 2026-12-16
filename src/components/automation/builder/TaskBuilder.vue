<script setup lang="ts">
import {
  ArrowLeft,
  CheckCircle2,
  Eye,
  EyeOff,
  FilePlus2,
  Plus,
  Save,
  Settings2,
  Trash2,
} from "@lucide/vue";
import { computed, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import ActionPalette from "@/components/automation/builder/ActionPalette.vue";
import PackageMetaDialog from "@/components/automation/builder/PackageMetaDialog.vue";
import StepInspector from "@/components/automation/builder/StepInspector.vue";
import VariablePicker from "@/components/automation/builder/VariablePicker.vue";
import StepList from "@/components/automation/builder/StepList.vue";
import TaskCard from "@/components/automation/builder/TaskCard.vue";
import { Button } from "@/components/ui/button";
import { buildPackageSource, sourceToDraft } from "@/lib/automation-yaml";
import { clonePlain } from "@/lib/plain-clone";
import {
  createUid,
  defaultDocument,
  defaultHandler,
  defaultPackageDraft,
  defaultStep,
  defaultTask,
} from "@/lib/automation-templates";
import { toolErrorText } from "@/lib/tool-error";
import { useAutomationStore } from "@/stores/automation";
import type {
  HandlerDraft,
  PackageInfo,
  PackageSource,
  StepActionKind,
  StepDraft,
  TaskCommand,
  TaskDocumentDraft,
  TaskDraft,
  TaskPackageDraft,
  TaskSaved,
  VarRowDraft,
} from "@/types/automation";

const props = defineProps<{ source: PackageSource | null }>();
const emit = defineEmits<{
  (event: "back"): void;
  (event: "saved", saved: TaskSaved): void;
}>();

const { t } = useI18n();
const automation = useAutomationStore();

let initialDraft: TaskPackageDraft;
let parseError: string | null = null;
try {
  initialDraft = props.source ? sourceToDraft(props.source) : defaultPackageDraft();
} catch (cause: unknown) {
  parseError = cause instanceof Error ? cause.message : String(cause);
  initialDraft = defaultPackageDraft();
}

const draft = ref<TaskPackageDraft>(initialDraft);
const activeFile = ref(draft.value.commands[0]?.taskFile ?? "task.yaml");
const selectedTaskUid = ref<string | null>(null);
const selectedStepUid = ref<string | null>(null);
const activeListId = ref<string | null>(null);
const metaOpen = ref(false);
const showYaml = ref(false);
const saving = ref(false);
const validating = ref(false);
const validationError = ref<string | null>(null);
const validationOk = ref(false);

function ensureDocFor(file: string): void {
  if (!draft.value.documents[file]) {
    draft.value.documents = { ...draft.value.documents, [file]: defaultDocument() };
  }
}

function ensureAllDocs(): void {
  const documents = { ...draft.value.documents };
  for (const command of draft.value.commands) {
    if (!documents[command.taskFile]) documents[command.taskFile] = defaultDocument();
  }
  draft.value.documents = documents;
}

ensureAllDocs();
const firstTask = currentDoc().tasks[0];
if (firstTask) {
  selectedTaskUid.value = firstTask.uid;
  activeListId.value = defaultListId(firstTask);
}

if (parseError) {
  toast.warning(t("automation.builder.parseError", { message: parseError }));
}

function currentDoc(): TaskDocumentDraft {
  return draft.value.documents[activeFile.value] ?? defaultDocument();
}

function defaultListId(task: TaskDraft): string {
  if (task.mode === "condition") return `task:${task.uid}:then`;
  return `task:${task.uid}:steps`;
}

interface StepLocation {
  listId: string;
  list: StepDraft[];
  index: number;
  step: StepDraft;
  taskUid: string | null;
}

function findStepRefInList(list: StepDraft[], uid: string): StepDraft | null {
  for (const step of list) {
    if (step.uid === uid) return step;
    if (step.action === "if") {
      const nested =
        findStepRefInList(step.thenSteps, uid) ?? findStepRefInList(step.elseSteps, uid);
      if (nested) return nested;
    }
  }
  return null;
}

function findStepRef(doc: TaskDocumentDraft, uid: string): StepDraft | null {
  for (const task of doc.tasks) {
    for (const list of [task.steps, task.thenSteps, task.elseSteps, task.onFailure]) {
      const found = findStepRefInList(list, uid);
      if (found) return found;
    }
  }
  for (const handler of doc.handlers) {
    const found = findStepRefInList(handler.steps, uid);
    if (found) return found;
  }
  return null;
}

function getListById(doc: TaskDocumentDraft, listId: string): StepDraft[] | null {
  const parts = listId.split(":");
  if (parts.length !== 3) return null;
  const [kind, uid, section] = parts;
  if (kind === "task") {
    const task = doc.tasks.find((item) => item.uid === uid);
    if (!task) return null;
    if (section === "steps") return task.steps;
    if (section === "then") return task.thenSteps;
    if (section === "else") return task.elseSteps;
    if (section === "onFailure") return task.onFailure;
    return null;
  }
  if (kind === "handler" && section === "steps") {
    const handler = doc.handlers.find((item) => item.uid === uid);
    return handler ? handler.steps : null;
  }
  if (kind === "if") {
    const step = findStepRef(doc, uid);
    if (!step) return null;
    if (section === "then") return step.thenSteps;
    if (section === "else") return step.elseSteps;
    return null;
  }
  return null;
}

function findStepLocation(doc: TaskDocumentDraft, uid: string): StepLocation | null {
  const search = (
    list: StepDraft[],
    listId: string,
    taskUid: string | null,
  ): StepLocation | null => {
    for (let index = 0; index < list.length; index += 1) {
      const step = list[index];
      if (step.uid === uid) {
        return { listId, list, index, step, taskUid };
      }
      if (step.action === "if") {
        const nested =
          search(step.thenSteps, `if:${step.uid}:then`, taskUid) ??
          search(step.elseSteps, `if:${step.uid}:else`, taskUid);
        if (nested) return nested;
      }
    }
    return null;
  };

  for (const task of doc.tasks) {
    for (const [listId, list] of [
      [`task:${task.uid}:steps`, task.steps],
      [`task:${task.uid}:then`, task.thenSteps],
      [`task:${task.uid}:else`, task.elseSteps],
      [`task:${task.uid}:onFailure`, task.onFailure],
    ] as Array<[string, StepDraft[]]>) {
      const found = search(list, listId, task.uid);
      if (found) return found;
    }
  }
  for (const handler of doc.handlers) {
    const found = search(handler.steps, `handler:${handler.uid}:steps`, null);
    if (found) return found;
  }
  return null;
}

const currentDocComputed = computed(() => currentDoc());
const selectedStep = computed<StepDraft | null>(() => {
  if (!selectedStepUid.value) return null;
  return findStepLocation(currentDocComputed.value, selectedStepUid.value)?.step ?? null;
});
const previewSource = computed(() => buildPackageSource(draft.value));
const previewYaml = computed(() => previewSource.value.files[activeFile.value] ?? "");

function assignDoc(next: TaskDocumentDraft): void {
  draft.value = {
    ...draft.value,
    documents: { ...draft.value.documents, [activeFile.value]: next },
  };
}

function mutateDoc(mutator: (doc: TaskDocumentDraft) => void): void {
  const next = clonePlain(currentDoc());
  mutator(next);
  assignDoc(next);
}

function selectCommandFile(file: string): void {
  if (activeFile.value === file) return;
  activeFile.value = file;
  ensureDocFor(file);
  const doc = currentDoc();
  const task = doc.tasks[0] ?? null;
  selectedTaskUid.value = task?.uid ?? null;
  selectedStepUid.value = null;
  activeListId.value = task ? defaultListId(task) : null;
  validationError.value = null;
  validationOk.value = false;
}

function selectTask(task: TaskDraft): void {
  selectedTaskUid.value = task.uid;
  selectedStepUid.value = null;
  activeListId.value = defaultListId(task);
}

function selectStep(uid: string): void {
  const location = findStepLocation(currentDoc(), uid);
  if (!location) return;
  selectedStepUid.value = uid;
  activeListId.value =
    location.step.action === "if" ? `if:${location.step.uid}:then` : location.listId;
  if (location.taskUid) selectedTaskUid.value = location.taskUid;
}

function focusList(listId: string): void {
  activeListId.value = listId;
}

function handlePaletteAdd(action: StepActionKind): void {
  const next = clonePlain(currentDoc());
  let target =
    activeListId.value && getListById(next, activeListId.value) ? activeListId.value : null;
  if (!target) {
    const selected = next.tasks.find((task) => task.uid === selectedTaskUid.value);
    if (selected?.mode === "steps") target = `task:${selected.uid}:steps`;
    else if (selected?.mode === "condition") target = `task:${selected.uid}:then`;
  }
  const step = defaultStep(action);
  if (target) {
    getListById(next, target)?.push(step);
  } else {
    const task = defaultTask("steps");
    task.steps = [step];
    next.tasks.push(task);
    selectedTaskUid.value = task.uid;
    target = `task:${task.uid}:steps`;
  }
  activeListId.value = target;
  selectedStepUid.value = step.uid;
  assignDoc(next);
}

function handleDrop(payload: { listId: string; index: number; data: unknown }): void {
  if (!payload.data || typeof payload.data !== "object") return;
  const data = payload.data as { kind?: string; action?: StepActionKind; uid?: string };
  const next = clonePlain(currentDoc());
  if (data.kind === "condition") {
    if (payload.listId.startsWith("if:")) return;
    const task = defaultTask("condition");
    const parts = payload.listId.split(":");
    const ownerIndex =
      parts[0] === "task" ? next.tasks.findIndex((item) => item.uid === parts[1]) : -1;
    const insertAt = ownerIndex >= 0 ? ownerIndex + 1 : next.tasks.length;
    next.tasks.splice(insertAt, 0, task);
    selectedTaskUid.value = task.uid;
    selectedStepUid.value = null;
    activeListId.value = defaultListId(task);
    assignDoc(next);
    return;
  }
  const targetList = getListById(next, payload.listId);
  if (!targetList) return;
  let insertIndex = Math.max(0, Math.min(payload.index, targetList.length));

  if (data.kind === "action" && data.action) {
    const step = defaultStep(data.action);
    targetList.splice(insertIndex, 0, step);
    selectedStepUid.value = step.uid;
    activeListId.value = payload.listId;
    const taskUid = payload.listId.startsWith("task:") ? payload.listId.split(":")[1] : null;
    if (taskUid) selectedTaskUid.value = taskUid;
    assignDoc(next);
    return;
  }
  if (data.kind === "step" && data.uid) {
    const location = findStepLocation(next, data.uid);
    if (!location) return;
    const [step] = location.list.splice(location.index, 1);
    insertIndex = Math.max(0, Math.min(insertIndex, targetList.length));
    targetList.splice(insertIndex, 0, step);
    selectedStepUid.value = step.uid;
    activeListId.value = payload.listId;
    const taskUid = payload.listId.startsWith("task:") ? payload.listId.split(":")[1] : null;
    if (taskUid) selectedTaskUid.value = taskUid;
    assignDoc(next);
    return;
  }
  if (data.kind === "task" && data.uid) {
    handleTaskDrop(data, next.tasks.length);
  }
}

function handleTaskDrop(data: unknown, targetIndex: number): void {
  if (!data || typeof data !== "object") return;
  const payload = data as { kind?: string; uid?: string; action?: StepActionKind };
  const next = clonePlain(currentDoc());
  if (payload.kind === "condition") {
    const task = defaultTask("condition");
    const index = Math.max(0, Math.min(targetIndex, next.tasks.length));
    next.tasks.splice(index, 0, task);
    selectedTaskUid.value = task.uid;
    selectedStepUid.value = null;
    activeListId.value = defaultListId(task);
    assignDoc(next);
    return;
  }
  if (payload.kind === "task" && payload.uid) {
    const from = next.tasks.findIndex((task) => task.uid === payload.uid);
    if (from < 0) return;
    let index = targetIndex;
    const [task] = next.tasks.splice(from, 1);
    index = Math.max(0, Math.min(index, next.tasks.length));
    next.tasks.splice(index, 0, task);
    assignDoc(next);
    return;
  }
  if (payload.kind === "action" && payload.action) {
    const task = defaultTask("steps");
    task.steps = [defaultStep(payload.action)];
    const index = Math.max(0, Math.min(targetIndex, next.tasks.length));
    next.tasks.splice(index, 0, task);
    selectedTaskUid.value = task.uid;
    selectedStepUid.value = task.steps[0].uid;
    activeListId.value = `task:${task.uid}:steps`;
    assignDoc(next);
  }
}

function onTaskEndDrop(event: DragEvent): void {
  const raw = event.dataTransfer?.getData("application/x-automation");
  if (!raw) return;
  try {
    handleTaskDrop(JSON.parse(raw), currentDocComputed.value.tasks.length);
  } catch {
    // ignore malformed drag payloads
  }
}

function updateTask(uid: string, patch: Partial<TaskDraft>): void {
  mutateDoc((doc) => {
    const task = doc.tasks.find((item) => item.uid === uid);
    if (!task) return;
    Object.assign(task, patch);
    if (task.mode === "steps" && !task.steps.length) task.steps = [defaultStep("run")];
    if (task.mode === "condition" && !task.thenSteps.length) task.thenSteps = [defaultStep("run")];
    if (task.mode === "run" && !task.run) task.run = "echo hello";
  });
  if (selectedTaskUid.value === uid && patch.mode) {
    const task = currentDoc().tasks.find((item) => item.uid === uid);
    if (task) {
      selectedStepUid.value = null;
      activeListId.value = defaultListId(task);
    }
  }
}

function updateStep(patch: Partial<StepDraft>): void {
  if (!selectedStepUid.value) return;
  const uid = selectedStepUid.value;
  mutateDoc((doc) => {
    const location = findStepLocation(doc, uid);
    if (location) Object.assign(location.step, patch);
  });
}

function refreshStepUids(step: StepDraft): void {
  step.uid = createUid("step");
  if (step.action === "if") {
    for (const nested of [...step.thenSteps, ...step.elseSteps]) refreshStepUids(nested);
  }
}

function handleStepAction(payload: {
  listId: string;
  uid: string;
  action: "up" | "down" | "duplicate" | "delete";
}): void {
  mutateDoc((doc) => {
    const list = getListById(doc, payload.listId);
    if (!list) return;
    const index = list.findIndex((step) => step.uid === payload.uid);
    if (index < 0) return;
    if (payload.action === "delete") {
      list.splice(index, 1);
      if (selectedStepUid.value === payload.uid) selectedStepUid.value = null;
      return;
    }
    if (payload.action === "duplicate") {
      const copy = clonePlain(list[index]);
      refreshStepUids(copy);
      list.splice(index + 1, 0, copy);
      selectedStepUid.value = copy.uid;
      activeListId.value = payload.listId;
      return;
    }
    const target = payload.action === "up" ? index - 1 : index + 1;
    if (target < 0 || target >= list.length) return;
    [list[index], list[target]] = [list[target], list[index]];
  });
}

function addTask(mode: TaskDraft["mode"]): void {
  mutateDoc((doc) => {
    const task = defaultTask(mode);
    doc.tasks.push(task);
    selectedTaskUid.value = task.uid;
    selectedStepUid.value = null;
    activeListId.value = defaultListId(task);
  });
}

function deleteTask(uid: string): void {
  mutateDoc((doc) => {
    doc.tasks = doc.tasks.filter((task) => task.uid !== uid);
    if (!doc.tasks.length) doc.tasks = [defaultTask("steps")];
    if (selectedTaskUid.value === uid) {
      selectedTaskUid.value = doc.tasks[0].uid;
      selectedStepUid.value = null;
      activeListId.value = defaultListId(doc.tasks[0]);
    }
  });
}

function moveTask(uid: string, direction: -1 | 1): void {
  mutateDoc((doc) => {
    const index = doc.tasks.findIndex((task) => task.uid === uid);
    const target = index + direction;
    if (index < 0 || target < 0 || target >= doc.tasks.length) return;
    [doc.tasks[index], doc.tasks[target]] = [doc.tasks[target], doc.tasks[index]];
  });
}

function addHandler(): void {
  mutateDoc((doc) => {
    doc.handlers.push(defaultHandler());
  });
}

function updateHandler(uid: string, patch: Partial<HandlerDraft>): void {
  mutateDoc((doc) => {
    const handler = doc.handlers.find((item) => item.uid === uid);
    if (handler) Object.assign(handler, patch);
  });
}

function removeHandler(uid: string): void {
  mutateDoc((doc) => {
    doc.handlers = doc.handlers.filter((handler) => handler.uid !== uid);
  });
}

function addVar(): void {
  mutateDoc((doc) => {
    doc.vars.push({ key: "", type: "string", value: "" });
  });
}

function updateVar(index: number, patch: Partial<VarRowDraft>): void {
  mutateDoc((doc) => {
    if (doc.vars[index]) doc.vars[index] = { ...doc.vars[index], ...patch };
  });
}

function removeVar(index: number): void {
  mutateDoc((doc) => {
    doc.vars.splice(index, 1);
  });
}

function applyMeta(payload: {
  info: PackageInfo;
  commands: TaskCommand[];
  infoText: string;
  version: string;
}): void {
  const oldCommands = draft.value.commands;
  const documents = { ...draft.value.documents };
  payload.commands.forEach((command, index) => {
    const old = oldCommands[index];
    if (old && old.taskFile !== command.taskFile && documents[old.taskFile]) {
      documents[command.taskFile] = documents[old.taskFile];
      delete documents[old.taskFile];
    }
    if (!documents[command.taskFile]) documents[command.taskFile] = defaultDocument();
  });
  const keep = new Set(payload.commands.map((command) => command.taskFile));
  for (const key of Object.keys(documents)) {
    if (!keep.has(key)) delete documents[key];
  }
  draft.value = {
    ...draft.value,
    info: payload.info,
    commands: payload.commands,
    documents,
    infoText: payload.infoText,
    version: payload.version,
  };
  if (!payload.commands.some((command) => command.taskFile === activeFile.value)) {
    activeFile.value = payload.commands[0]?.taskFile ?? "task.yaml";
  }
  ensureAllDocs();
  const task = currentDoc().tasks[0];
  if (task) {
    selectedTaskUid.value = task.uid;
    activeListId.value = defaultListId(task);
  }
  selectedStepUid.value = null;
}

async function validateAll(showToast = true): Promise<PackageSource | null> {
  validating.value = true;
  validationError.value = null;
  try {
    const source = buildPackageSource(draft.value);
    for (const command of source.commands) {
      const yaml = source.files[command.taskFile];
      if (yaml === undefined) throw new Error(`${command.taskFile}: missing`);
      await automation.validateTaskYaml(yaml);
    }
    validationOk.value = true;
    if (showToast) toast.success(t("automation.builder.valid"));
    return source;
  } catch (cause: unknown) {
    validationOk.value = false;
    const message = toolErrorText(t, cause);
    validationError.value = message;
    if (showToast) toast.error(t("automation.builder.validateFailed", { message }));
    return null;
  } finally {
    validating.value = false;
  }
}

async function save(): Promise<void> {
  if (saving.value) return;
  saving.value = true;
  try {
    const source = await validateAll(false);
    if (!source) {
      toast.error(t("automation.builder.validateFailed", { message: validationError.value ?? "" }));
      return;
    }
    const saved = await automation.saveTaskSource(source);
    toast.success(
      t("automation.builder.saveSuccess", { code: saved.taskCode, md5: saved.md5.slice(0, 8) }),
    );
    emit("saved", saved);
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    saving.value = false;
  }
}

watch(activeFile, (file) => {
  ensureDocFor(file);
});

watch(
  draft,
  () => {
    validationOk.value = false;
  },
  { deep: true },
);

const inputClass =
  "h-7 w-full rounded border border-hairline bg-well px-2 text-[10.5px] outline-none focus:border-signal/40";
</script>

<template>
  <div class="flex min-h-0 min-w-0 flex-1 flex-col">
    <header class="flex h-[52px] shrink-0 items-center gap-2 border-b border-hairline bg-well px-3">
      <Button variant="ghost" size="sm" class="h-8 gap-1.5 text-[11px]" @click="emit('back')">
        <ArrowLeft class="size-3.5" />
        {{ t("automation.builder.back") }}
      </Button>
      <div class="min-w-0 flex-1">
        <p class="truncate text-[12.5px] font-semibold">
          {{ source ? t("automation.builder.editTitle") : t("automation.builder.newTitle") }}
          <span class="ml-1.5 font-normal text-muted-foreground">{{ draft.info.name }}</span>
        </p>
        <p class="numeric truncate text-[10px] text-muted-foreground">
          {{ draft.info.taskCode }} · {{ draft.version }}
        </p>
      </div>
      <select
        :value="activeFile"
        class="h-8 max-w-[200px] rounded-lg border border-hairline-strong bg-well px-2 text-[11px] text-foreground outline-none"
        @change="selectCommandFile(($event.target as HTMLSelectElement).value)"
      >
        <option v-for="command in draft.commands" :key="command.taskFile" :value="command.taskFile">
          {{ command.name }} ({{ command.taskFile }})
        </option>
      </select>
      <Button variant="outline" size="sm" class="h-8 gap-1.5 text-[11px]" @click="metaOpen = true">
        <Settings2 class="size-3.5" />
        {{ t("automation.builder.packageInfo") }}
      </Button>
      <Button
        variant="outline"
        size="sm"
        class="h-8 gap-1.5 text-[11px]"
        :disabled="validating"
        @click="validateAll(true)"
      >
        <CheckCircle2 class="size-3.5" />
        {{ validating ? t("automation.builder.validating") : t("automation.builder.validate") }}
      </Button>
      <Button
        variant="outline"
        size="sm"
        class="h-8 gap-1.5 text-[11px]"
        @click="showYaml = !showYaml"
      >
        <EyeOff v-if="showYaml" class="size-3.5" />
        <Eye v-else class="size-3.5" />
        {{ showYaml ? t("automation.builder.hideYaml") : t("automation.builder.showYaml") }}
      </Button>
      <Button
        size="sm"
        class="h-8 gap-1.5 text-[11px]"
        :disabled="saving || validating"
        @click="save"
      >
        <Save class="size-3.5" />
        {{ saving ? t("automation.builder.saving") : t("automation.builder.save") }}
      </Button>
    </header>

    <p
      v-if="validationError"
      class="shrink-0 border-b border-error/20 bg-error/10 px-3 py-2 text-[11px] text-error"
    >
      {{ validationError }}
    </p>
    <p
      v-else-if="validationOk"
      class="shrink-0 border-b border-signal/20 bg-signal/10 px-3 py-2 text-[11px] text-signal"
    >
      {{ t("automation.builder.valid") }}
    </p>

    <div class="flex min-h-0 flex-1">
      <ActionPalette @add="handlePaletteAdd" @add-condition="addTask('condition')" />

      <main class="scrollbar-thin min-h-0 min-w-0 flex-1 overflow-y-auto p-3">
        <div class="mx-auto max-w-[880px] space-y-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 class="text-[12.5px] font-semibold">{{ t("automation.builder.taskList") }}</h2>
              <p class="text-[10px] text-muted-foreground">
                {{ t("automation.builder.dragHint") }}
              </p>
            </div>
            <div class="flex flex-wrap items-center gap-1.5">
              <Button
                variant="outline"
                size="sm"
                class="h-7 gap-1 text-[10.5px]"
                @click="addTask('steps')"
              >
                <Plus class="size-3" />
                {{ t("automation.builder.addStepsTask") }}
              </Button>
              <Button
                variant="outline"
                size="sm"
                class="h-7 gap-1 text-[10.5px]"
                @click="addTask('condition')"
              >
                <Plus class="size-3" />
                {{ t("automation.builder.addCondition") }}
              </Button>
              <Button
                variant="outline"
                size="sm"
                class="h-7 gap-1 text-[10.5px]"
                @click="addTask('run')"
              >
                <Plus class="size-3" />
                {{ t("automation.builder.addRunTask") }}
              </Button>
            </div>
          </div>

          <TaskCard
            v-for="(task, index) in currentDocComputed.tasks"
            :key="task.uid"
            :task="task"
            :index="index"
            :total="currentDocComputed.tasks.length"
            :selected="selectedTaskUid === task.uid"
            :selected-step-uid="selectedStepUid"
            :delims="currentDocComputed.delims"
            @update-task="(patch) => updateTask(task.uid, patch)"
            @delete-task="deleteTask(task.uid)"
            @move-task="(direction) => moveTask(task.uid, direction)"
            @select-task="selectTask(task)"
            @select-step="selectStep"
            @focus-list="focusList"
            @drop="handleDrop"
            @step-action="handleStepAction"
            @task-drop-before="(data) => handleTaskDrop(data, index)"
          />

          <div
            class="flex min-h-[34px] items-center justify-center rounded-xl border border-dashed border-hairline text-[10px] text-muted-foreground"
            @dragover.prevent
            @drop.prevent="onTaskEndDrop"
          >
            {{ t("automation.builder.addTask") }}
          </div>

          <details class="rounded-xl border border-hairline bg-well-soft px-3 py-2.5" open>
            <summary
              class="flex cursor-pointer items-center justify-between text-[11.5px] font-semibold"
            >
              <span
                >{{ t("automation.builder.handlers") }} ({{
                  currentDocComputed.handlers.length
                }})</span
              >
              <Button
                variant="outline"
                size="sm"
                class="h-6 gap-1 text-[10px]"
                @click.stop.prevent="addHandler"
              >
                <Plus class="size-3" />
                {{ t("automation.builder.addHandler") }}
              </Button>
            </summary>
            <p
              v-if="!currentDocComputed.handlers.length"
              class="mt-2 text-[10.5px] text-muted-foreground"
            >
              {{ t("automation.builder.handlerEmpty") }}
            </p>
            <div class="mt-2 space-y-2">
              <article
                v-for="handler in currentDocComputed.handlers"
                :key="handler.uid"
                class="rounded-lg border border-hairline bg-well p-2.5"
              >
                <div class="flex items-end gap-2">
                  <label class="flex-1 space-y-1">
                    <span class="text-[10px] text-muted-foreground">{{
                      t("automation.builder.handlerName")
                    }}</span>
                    <input
                      :value="handler.name"
                      :class="inputClass"
                      @input="
                        updateHandler(handler.uid, {
                          name: ($event.target as HTMLInputElement).value,
                        })
                      "
                    />
                  </label>
                  <button
                    type="button"
                    class="mb-1 flex size-7 items-center justify-center rounded text-muted-foreground hover:bg-error/10 hover:text-error"
                    :title="t('automation.builder.deleteHandler')"
                    @click="removeHandler(handler.uid)"
                  >
                    <Trash2 class="size-3.5" />
                  </button>
                </div>
                <div class="mt-2 space-y-1">
                  <div class="flex items-center justify-between gap-2">
                    <label class="text-[10px] text-muted-foreground">{{
                      t("automation.builder.handlerRun")
                    }}</label>
                    <VariablePicker :delims="currentDocComputed.delims" />
                  </div>
                  <input
                    :value="handler.run"
                    :class="inputClass"
                    placeholder="systemctl restart nginx"
                    @input="
                      updateHandler(handler.uid, { run: ($event.target as HTMLInputElement).value })
                    "
                  />
                </div>
                <label class="mt-1.5 flex items-center gap-2 text-[10px] text-muted-foreground">
                  <input
                    type="checkbox"
                    class="accent-[var(--signal)]"
                    :checked="handler.raw"
                    @change="
                      updateHandler(handler.uid, {
                        raw: ($event.target as HTMLInputElement).checked,
                      })
                    "
                  />
                  {{ t("automation.builder.raw") }}
                </label>
                <div v-if="!handler.run.trim()" class="mt-2">
                  <StepList
                    :list-id="`handler:${handler.uid}:steps`"
                    :steps="handler.steps"
                    :selected-step-uid="selectedStepUid"
                    :label="t('automation.builder.handlerSteps')"
                    compact
                    @select-step="selectStep"
                    @focus-list="focusList"
                    @drop="handleDrop"
                    @step-action="handleStepAction"
                  />
                </div>
              </article>
            </div>
          </details>

          <details class="rounded-xl border border-hairline bg-well-soft px-3 py-2.5" open>
            <summary class="text-[11.5px] font-semibold">
              {{ t("automation.builder.vars") }} ({{ currentDocComputed.vars.length }})
            </summary>
            <div class="mt-2 space-y-2">
              <div class="flex items-center gap-2">
                <label class="text-[10px] text-muted-foreground">{{
                  t("automation.builder.delims")
                }}</label>
                <select
                  :value="currentDocComputed.delims"
                  class="h-7 rounded border border-hairline bg-well px-2 text-[10.5px] outline-none"
                  @change="
                    mutateDoc((doc) => {
                      doc.delims = ($event.target as HTMLSelectElement)
                        .value as TaskDocumentDraft['delims'];
                    })
                  "
                >
                  <option value="">{{ t("automation.builder.delimsDefault") }}</option>
                  <option value="dollar">{{ t("automation.builder.delimsDollar") }}</option>
                  <option value="go">{{ t("automation.builder.delimsGo") }}</option>
                </select>
              </div>
              <div
                v-for="(row, index) in currentDocComputed.vars"
                :key="index"
                class="grid grid-cols-[1fr_90px_1fr_28px] items-center gap-1.5"
              >
                <input
                  :value="row.key"
                  :class="inputClass"
                  :placeholder="t('automation.builder.varKey')"
                  @input="updateVar(index, { key: ($event.target as HTMLInputElement).value })"
                />
                <select
                  :value="row.type"
                  :class="inputClass"
                  @change="
                    updateVar(index, {
                      type: ($event.target as HTMLSelectElement).value as VarRowDraft['type'],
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
                  :placeholder="t('automation.builder.varValue')"
                  @input="updateVar(index, { value: ($event.target as HTMLInputElement).value })"
                />
                <button
                  type="button"
                  class="flex size-7 items-center justify-center rounded text-muted-foreground hover:bg-error/10 hover:text-error"
                  @click="removeVar(index)"
                >
                  <Trash2 class="size-3" />
                </button>
              </div>
              <button
                type="button"
                class="flex h-7 w-full items-center justify-center gap-1 rounded border border-dashed border-hairline text-[10px] text-muted-foreground hover:border-hairline-strong hover:text-foreground"
                @click="addVar"
              >
                <FilePlus2 class="size-3" />
                {{ t("automation.builder.addVar") }}
              </button>
            </div>
          </details>
        </div>
      </main>

      <StepInspector
        :step="selectedStep"
        :delims="currentDocComputed.delims"
        @update="updateStep"
      />

      <aside
        v-if="showYaml"
        class="flex h-full min-h-0 w-[360px] shrink-0 flex-col border-l border-hairline bg-overlay-1"
      >
        <header
          class="flex h-[44px] shrink-0 items-center justify-between border-b border-hairline px-3"
        >
          <span class="text-[11px] font-semibold">{{ t("automation.builder.yamlPreview") }}</span>
          <span class="numeric text-[10px] text-muted-foreground">{{ activeFile }}</span>
        </header>
        <pre
          class="scrollbar-thin min-h-0 flex-1 overflow-auto whitespace-pre-wrap p-3 font-mono text-[10.5px] leading-relaxed text-muted-foreground"
          >{{ previewYaml }}</pre>
      </aside>
    </div>

    <PackageMetaDialog
      v-model:open="metaOpen"
      :info="draft.info"
      :commands="draft.commands"
      :info-text="draft.infoText"
      :version="draft.version"
      :delims="currentDocComputed.delims"
      @apply="applyMeta"
    />
  </div>
</template>
