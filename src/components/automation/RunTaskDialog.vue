<script setup lang="ts">
import { CheckCircle2, CircleStop, History, LoaderCircle, Play, XCircle } from "@lucide/vue";
import { computed, nextTick, reactive, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { useAutomationStore } from "@/stores/automation";
import { useSettingsStore } from "@/stores/settings";
import { useSshStore } from "@/stores/ssh";
import { hostInputFromProfile, resolveProjectHostInput } from "@/lib/automation-hosts";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import type { CommandParam, PackageSource, TaskCommand } from "@/types/automation";

const open = defineModel<boolean>("open", { default: false });
const props = defineProps<{
  taskCode?: string;
  md5?: string;
  quickProfileId?: string | null;
  initialCommand?: string | null;
}>();
const emit = defineEmits<{ (event: "view-history", historyId: string): void }>();

const { t } = useI18n();
const automation = useAutomationStore();
const ssh = useSshStore();
const settings = useSettingsStore();

const loading = ref(false);
const loadError = ref<string | null>(null);
const starting = ref(false);
const actionError = ref<string | null>(null);
const source = ref<PackageSource | null>(null);
const pickedTaskCode = ref("");
const pickedMd5 = ref("");
const commandFile = ref("");
const params = ref<Record<string, string>>({});
const selectedProjectId = ref("");
const selectedHostIndexes = ref<number[]>([]);
const options = reactive({
  dryRun: false,
  verbose: false,
  autoBecome: true,
  strictVars: false,
  diff: false,
  uploadHistory: true,
});
const currentRunId = ref<string | null>(null);
const logBox = ref<HTMLElement | null>(null);

const quick = computed(() => Boolean(props.quickProfileId));
const needsTaskPicker = computed(() => !props.taskCode || !props.md5);
const resolvedTaskCode = computed(() => props.taskCode || pickedTaskCode.value);
const resolvedMd5 = computed(() => props.md5 || pickedMd5.value);
const availableVersions = computed(() =>
  automation.taskGroups.flatMap((group) =>
    group.versions
      .filter((version) => version.status !== "not_downloaded")
      .map((version) => ({ ...version, groupName: group.name })),
  ),
);
const selectedVersionKey = computed(() =>
  resolvedTaskCode.value && resolvedMd5.value
    ? `${resolvedTaskCode.value}::${resolvedMd5.value}`
    : "",
);

function versionKey(taskCode: string, md5: string): string {
  return `${taskCode}::${md5}`;
}

function pickVersion(key: string): void {
  const [taskCode, md5] = key.split("::");
  pickedTaskCode.value = taskCode ?? "";
  pickedMd5.value = md5 ?? "";
  void load();
}
const quickProfile = computed(() =>
  quick.value
    ? (ssh.profiles.find((profile) => profile.id === props.quickProfileId) ?? null)
    : null,
);
const commands = computed<TaskCommand[]>(() => source.value?.commands ?? []);
const activeCommand = computed<TaskCommand | null>(
  () => commands.value.find((command) => command.taskFile === commandFile.value) ?? null,
);
const activeParams = computed<CommandParam[]>(() => activeCommand.value?.params ?? []);
const activeProject = computed(
  () => automation.projects.find((project) => project.id === selectedProjectId.value) ?? null,
);
const run = computed(() => (currentRunId.value ? automation.runs[currentRunId.value] : null));
const running = computed(() => run.value?.status === "running" || run.value?.status === "pending");
const runLogs = computed(() => run.value?.logs ?? []);
const hostStates = computed(() => {
  if (run.value?.hosts.length) return run.value.hosts;
  if (run.value?.result) {
    return run.value.result.hosts.map((host) => ({
      host: host.ip,
      state: host.status,
      detail: host.error ?? null,
    }));
  }
  return [];
});
const statusLabel = computed(() => {
  const status = run.value?.status;
  if (!status) return "";
  if (status === "success") return t("automation.run.success");
  if (status === "failed") return t("automation.run.failed");
  if (status === "stopped") return t("automation.run.stopped");
  if (status === "running") return t("automation.run.running");
  return t("automation.run.pending");
});

function defaultParamValue(param: CommandParam): string {
  const value = param.default;
  if (typeof value === "boolean") return value ? "true" : "false";
  if (value === null || value === undefined) return "";
  if (typeof value === "string" || typeof value === "number") return String(value);
  return JSON.stringify(value);
}

function initParams(command: TaskCommand): void {
  const next: Record<string, string> = {};
  for (const param of command.params) next[param.code] = defaultParamValue(param);
  params.value = next;
}

function selectCommand(file: string): void {
  commandFile.value = file;
  const command = commands.value.find((item) => item.taskFile === file);
  if (command) initParams(command);
}

async function load(): Promise<void> {
  actionError.value = null;
  if (!starting.value) loading.value = true;
  loadError.value = null;
  source.value = null;
  try {
    await ssh.init().catch(() => undefined);
    if (needsTaskPicker.value) {
      await automation.refreshTasks(settings.automationServerUrl).catch(() => undefined);
      const versions = availableVersions.value;
      const currentExists = versions.some(
        (version) => version.taskCode === pickedTaskCode.value && version.md5 === pickedMd5.value,
      );
      if (!currentExists && versions.length) {
        pickedTaskCode.value = versions[0].taskCode;
        pickedMd5.value = versions[0].md5;
      }
    }
    if (!resolvedTaskCode.value || !resolvedMd5.value) {
      return;
    }
    const loaded = await automation.loadTaskSource(resolvedTaskCode.value, resolvedMd5.value);
    source.value = loaded;
    const preferred =
      commands.value.find((command) => command.taskFile === props.initialCommand) ??
      commands.value[0];
    if (preferred) selectCommand(preferred.taskFile);
    else commandFile.value = "";

    if (!quick.value) {
      if (!automation.projects.length) {
        await automation.refreshProjects().catch(() => undefined);
      }
      if (!selectedProjectId.value && automation.projects.length) {
        selectedProjectId.value = automation.projects[0].id;
      }
      selectedHostIndexes.value = (activeProject.value?.hosts ?? []).map((_, index) => index);
    }
  } catch (cause: unknown) {
    loadError.value = toolErrorText(t, cause);
  } finally {
    if (!starting.value) loading.value = false;
  }
}

watch(
  () => [open.value, props.taskCode, props.md5, props.quickProfileId] as const,
  ([isOpen]) => {
    pickedTaskCode.value = props.taskCode ?? "";
    pickedMd5.value = props.md5 ?? "";
    if (!isOpen) return;
    currentRunId.value = null;
    actionError.value = null;
    void load();
  },
);

watch(
  selectedProjectId,
  () => {
    selectedHostIndexes.value = (activeProject.value?.hosts ?? []).map((_, index) => index);
  },
  { immediate: false },
);

function toggleHost(index: number): void {
  selectedHostIndexes.value = selectedHostIndexes.value.includes(index)
    ? selectedHostIndexes.value.filter((item) => item !== index)
    : [...selectedHostIndexes.value, index];
}

function selectAllHosts(): void {
  selectedHostIndexes.value = (activeProject.value?.hosts ?? []).map((_, index) => index);
}

function clearHosts(): void {
  selectedHostIndexes.value = [];
}

function enumOptions(param: CommandParam): Array<{ value: string; label: string }> {
  return (param.enumValues ?? "")
    .split(",")
    .map((item) => item.trim())
    .filter(Boolean)
    .map((item) => {
      const separator = item.indexOf(":");
      if (separator < 0) return { value: item, label: item };
      return { value: item.slice(0, separator), label: item.slice(separator + 1) };
    });
}

function fail(message: string): null {
  actionError.value = message;
  toast.error(message);
  return null;
}

function validateAndBuildParams(): Record<string, string> | null {
  const result: Record<string, string> = {};
  for (const param of activeParams.value) {
    let value = params.value[param.code] ?? "";
    if (param.type === "boolean") {
      value = value === "true" ? "true" : "false";
    } else if (param.type === "number") {
      if (value.trim() === "") {
        if (param.required) {
          return fail(`${param.name}: ${t("automation.run.required")}`);
        }
      } else {
        const parsed = Number(value);
        if (!Number.isFinite(parsed)) {
          return fail(`${param.name}: ${t("automation.run.invalidNumber")}`);
        }
        if (param.min !== undefined && parsed < param.min) {
          return fail(
            `${param.name}: ${t("automation.run.numberRange", { min: param.min, max: param.max ?? "∞" })}`,
          );
        }
        if (param.max !== undefined && parsed > param.max) {
          return fail(
            `${param.name}: ${t("automation.run.numberRange", { min: param.min ?? "-∞", max: param.max })}`,
          );
        }
      }
    } else if (param.type === "enum") {
      const allowed = enumOptions(param).map((option) => option.value);
      if (allowed.length && !allowed.includes(value)) {
        return fail(`${param.name}: ${t("automation.run.invalidEnum")}`);
      }
    } else if (param.type === "file") {
      value = value.trim();
      if (param.required && !value) {
        return fail(`${param.name}: ${t("automation.run.required")}`);
      }
    } else if (param.required && !value.trim()) {
      return fail(`${param.name}: ${t("automation.run.required")}`);
    }
    result[param.code] = value;
  }
  return result;
}

async function pickParamFile(param: CommandParam): Promise<void> {
  try {
    const path = await ipc.pickFile();
    if (path) params.value[param.code] = path;
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  }
}

async function start(): Promise<void> {
  if (starting.value || running.value) return;
  actionError.value = null;
  starting.value = true;
  try {
    if (loading.value || !source.value || !resolvedTaskCode.value || !resolvedMd5.value) {
      fail(t("automation.run.notReady"));
      return;
    }
    const values = validateAndBuildParams();
    if (!values) return;

    let hosts: ReturnType<typeof hostInputFromProfile>[];
    if (quick.value) {
      if (!quickProfile.value) {
        fail(t("automation.projects.noSshProfiles"));
        return;
      }
      const host = hostInputFromProfile(quickProfile.value, ssh);
      if (!host.ip || !host.username) {
        fail(t("automation.run.noHosts"));
        return;
      }
      hosts = [host];
    } else {
      const project = activeProject.value;
      if (!project || !selectedHostIndexes.value.length) {
        fail(t("automation.run.noHosts"));
        return;
      }
      hosts = await Promise.all(
        selectedHostIndexes.value
          .map((index) => project.hosts[index])
          .filter(Boolean)
          .map((host) => resolveProjectHostInput(host, ssh)),
      );
      if (hosts.some((host) => !host.ip || !host.username)) {
        fail(t("automation.run.noHosts"));
        return;
      }
    }

    if (
      hosts.some(
        (host) =>
          (host.auth === "password" && !host.password) || (host.auth === "key" && !host.keyPath),
      )
    ) {
      fail(t("automation.run.missingCredential"));
      return;
    }

    const info = await automation.startRun({
      taskCode: resolvedTaskCode.value,
      md5: resolvedMd5.value,
      command: commandFile.value,
      params: values,
      hosts,
      projectId: quick.value ? undefined : activeProject.value?.id,
      projectName: quick.value ? (quickProfile.value?.name ?? "quick") : activeProject.value?.name,
      projectSoft: quick.value ? "" : activeProject.value?.soft,
      projectOs: quick.value ? "" : activeProject.value?.os,
      projectArch: quick.value ? "" : activeProject.value?.arch,
      dryRun: options.dryRun,
      verbose: options.verbose,
      strictVars: options.strictVars,
      autoBecome: options.autoBecome,
      diff: options.diff,
      uploadHistory: options.uploadHistory,
      serverUrl: settings.automationServerUrl,
    });
    currentRunId.value = info.runId;
  } catch (cause: unknown) {
    fail(toolErrorText(t, cause));
  } finally {
    starting.value = false;
  }
}

async function stop(): Promise<void> {
  if (!currentRunId.value) return;
  try {
    await automation.stopRun(currentRunId.value);
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  }
}

function viewHistory(): void {
  const historyId = run.value?.historyId ?? currentRunId.value;
  if (!historyId) return;
  open.value = false;
  emit("view-history", historyId);
}

function formatTime(value: number): string {
  if (!value) return "—";
  return new Intl.DateTimeFormat(undefined, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  }).format(new Date(value));
}

watch(
  () => [runLogs.value.length, currentRunId.value] as const,
  async () => {
    await nextTick();
    if (logBox.value) logBox.value.scrollTop = logBox.value.scrollHeight;
  },
);
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="max-h-[92vh] gap-0 overflow-hidden border-hairline-strong bg-[color:var(--glass-strong)] p-0 backdrop-blur-2xl sm:max-w-[980px]"
    >
      <DialogHeader class="border-b border-hairline px-5 py-3.5">
        <DialogTitle class="flex items-center gap-2 text-[13.5px]">
          <span
            class="flex size-7 items-center justify-center rounded-lg border border-signal/25 bg-signal/10 text-signal"
          >
            <Play class="size-3.5" />
          </span>
          {{ quick ? t("automation.run.quickTitle") : t("automation.run.title") }}
          <span
            v-if="options.dryRun"
            class="rounded-full border border-warn/25 bg-warn/10 px-2 py-0.5 text-[10px] text-warn"
          >
            {{ t("automation.run.dryRunBadge") }}
          </span>
        </DialogTitle>
        <DialogDescription class="text-[11px] text-muted-foreground">
          {{
            quick
              ? t("automation.run.quickHint")
              : source?.info.description || source?.info.name || ""
          }}
        </DialogDescription>
      </DialogHeader>

      <div
        class="scrollbar-thin grid max-h-[calc(92vh-66px)] grid-cols-1 gap-0 overflow-y-auto lg:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)]"
      >
        <div class="space-y-3 border-hairline p-4 lg:border-r">
          <div v-if="needsTaskPicker && !loading" class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.run.selectTask")
            }}</Label>
            <select
              v-if="availableVersions.length"
              :value="selectedVersionKey"
              class="h-9 w-full rounded-lg border border-hairline-strong bg-well px-3 text-[12px] outline-none"
              @change="pickVersion(($event.target as HTMLSelectElement).value)"
            >
              <option value="" disabled>{{ t("automation.run.selectTask") }}</option>
              <option
                v-for="version in availableVersions"
                :key="versionKey(version.taskCode, version.md5)"
                :value="versionKey(version.taskCode, version.md5)"
              >
                {{ version.groupName }} · {{ version.name }} ({{ version.version }})
              </option>
            </select>
            <p v-else class="text-[11px] text-muted-foreground">
              {{ t("automation.run.noTasks") }}
            </p>
          </div>
          <p
            v-if="loadError"
            class="rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
          >
            {{ loadError }}
          </p>
          <p v-else-if="loading" class="text-[11px] text-muted-foreground">
            {{ t("automation.common.loading") }}
          </p>

          <template v-else-if="source">
            <div v-if="quick" class="rounded-lg border border-hairline bg-well-soft px-3 py-2">
              <p class="text-[10px] text-muted-foreground">{{ t("automation.run.currentHost") }}</p>
              <p class="numeric mt-0.5 text-[12px] font-medium">
                {{ quickProfile?.username }}@{{ quickProfile?.host }}:{{ quickProfile?.port }}
                <span class="text-[10px] font-normal text-muted-foreground">
                  ({{ quickProfile?.code || "888888" }})
                </span>
              </p>
            </div>

            <div class="space-y-1.5">
              <Label class="text-[11px] text-muted-foreground">{{
                t("automation.run.command")
              }}</Label>
              <select
                :value="commandFile"
                class="h-9 w-full rounded-lg border border-hairline-strong bg-well px-3 text-[12px] outline-none"
                @change="selectCommand(($event.target as HTMLSelectElement).value)"
              >
                <option
                  v-for="command in commands"
                  :key="command.taskFile"
                  :value="command.taskFile"
                >
                  {{ command.name }} ({{ command.taskFile }})
                </option>
              </select>
              <p v-if="activeCommand?.description" class="text-[10.5px] text-muted-foreground">
                {{ activeCommand.description }}
              </p>
            </div>

            <div class="space-y-2">
              <Label class="text-[11px] text-muted-foreground">{{
                t("automation.run.params")
              }}</Label>
              <p v-if="!activeParams.length" class="text-[11px] text-muted-foreground">
                {{ t("automation.run.noParams") }}
              </p>
              <div v-else class="grid grid-cols-2 gap-2.5">
                <div
                  v-for="param in activeParams"
                  :key="param.code"
                  class="space-y-1"
                  :class="param.type === 'boolean' || param.type === 'file' ? 'col-span-2' : ''"
                >
                  <label class="flex items-center gap-1 text-[10.5px] text-muted-foreground">
                    <span>{{ param.name || param.code }}</span>
                    <span class="numeric opacity-60">{{ param.code }}</span>
                    <span v-if="param.required" class="text-error">*</span>
                  </label>
                  <select
                    v-if="param.type === 'enum'"
                    v-model="params[param.code]"
                    class="h-8 w-full rounded-md border border-hairline-strong bg-well px-2 text-[11.5px] outline-none"
                  >
                    <option
                      v-for="option in enumOptions(param)"
                      :key="option.value"
                      :value="option.value"
                    >
                      {{ option.label }}
                    </option>
                  </select>
                  <label
                    v-else-if="param.type === 'boolean'"
                    class="flex h-8 cursor-pointer items-center gap-2 rounded-md border border-hairline bg-well px-2.5 text-[11.5px]"
                  >
                    <input
                      type="checkbox"
                      class="accent-[var(--signal)]"
                      :checked="params[param.code] === 'true'"
                      @change="
                        params[param.code] = ($event.target as HTMLInputElement).checked
                          ? 'true'
                          : 'false'
                      "
                    />
                    <span>{{ param.description || param.name || param.code }}</span>
                  </label>
                  <div v-else-if="param.type === 'file'" class="flex items-center gap-1.5">
                    <Input
                      v-model="params[param.code]"
                      class="h-8 flex-1 rounded-md border-hairline-strong bg-well font-mono text-[11px]"
                      :placeholder="t('automation.run.filePlaceholder')"
                    />
                    <button
                      type="button"
                      class="h-8 shrink-0 rounded-md border border-hairline-strong bg-well px-2.5 text-[11px] text-foreground transition-colors hover:bg-overlay-3"
                      @click="pickParamFile(param)"
                    >
                      {{ t("automation.run.pickFile") }}
                    </button>
                    <button
                      v-if="params[param.code]"
                      type="button"
                      class="h-8 shrink-0 rounded-md border border-hairline-strong bg-well px-2 text-[11px] text-muted-foreground transition-colors hover:bg-error/10 hover:text-error"
                      :title="t('automation.run.clearFile')"
                      @click="params[param.code] = ''"
                    >
                      ×
                    </button>
                  </div>
                  <Input
                    v-else
                    v-model="params[param.code]"
                    :type="param.type === 'number' ? 'number' : 'text'"
                    :min="param.min"
                    :max="param.max"
                    class="numeric h-8 rounded-md border-hairline-strong bg-well text-[11.5px]"
                    :placeholder="param.description || param.code"
                  />
                  <p
                    v-if="param.type === 'file' && !param.description"
                    class="text-[9.5px] text-muted-foreground"
                  >
                    {{ t("automation.run.fileHint") }}
                  </p>
                  <p
                    v-if="param.description && param.type !== 'boolean'"
                    class="text-[9.5px] text-muted-foreground"
                  >
                    {{ param.description }}
                    <template
                      v-if="
                        param.type === 'number' &&
                        (param.min !== undefined || param.max !== undefined)
                      "
                    >
                      ·
                      {{
                        t("automation.run.numberRange", {
                          min: param.min ?? "-∞",
                          max: param.max ?? "∞",
                        })
                      }}
                    </template>
                  </p>
                </div>
              </div>
            </div>

            <div v-if="!quick" class="space-y-2">
              <div class="flex items-center justify-between gap-2">
                <Label class="text-[11px] text-muted-foreground">{{
                  t("automation.run.hosts")
                }}</Label>
                <div class="flex items-center gap-2 text-[10px]">
                  <button type="button" class="text-signal hover:underline" @click="selectAllHosts">
                    {{ t("automation.run.selectAll") }}
                  </button>
                  <button
                    type="button"
                    class="text-muted-foreground hover:underline"
                    @click="clearHosts"
                  >
                    {{ t("automation.run.selectNone") }}
                  </button>
                </div>
              </div>
              <select
                v-model="selectedProjectId"
                class="h-8 w-full rounded-md border border-hairline-strong bg-well px-2 text-[11.5px] outline-none"
              >
                <option
                  v-for="project in automation.projects"
                  :key="project.id"
                  :value="project.id"
                >
                  {{ project.name }} ({{ project.hosts.length }})
                </option>
              </select>
              <div
                v-if="!activeProject"
                class="rounded-lg border border-dashed border-hairline px-3 py-3 text-[11px] text-muted-foreground"
              >
                {{ t("automation.projects.empty") }}
              </div>
              <div
                v-else
                class="scrollbar-thin max-h-[150px] space-y-1 overflow-y-auto rounded-lg border border-hairline bg-well-soft p-2"
              >
                <label
                  v-for="(host, index) in activeProject.hosts"
                  :key="`${host.profileId}-${index}`"
                  class="flex cursor-pointer items-center gap-2 rounded-md px-1.5 py-1 text-[11px] hover:bg-overlay-1"
                >
                  <input
                    type="checkbox"
                    class="accent-[var(--signal)]"
                    :checked="selectedHostIndexes.includes(index)"
                    @change="toggleHost(index)"
                  />
                  <span class="numeric min-w-0 flex-1 truncate">
                    {{ host.username }}@{{ host.ip }}:{{ host.port }}
                  </span>
                  <span class="numeric text-[10px] text-muted-foreground">
                    {{ host.code || "888888" }}
                  </span>
                </label>
              </div>
            </div>

            <div class="space-y-1.5 rounded-xl border border-hairline bg-well-soft p-3">
              <Label class="text-[11px] text-muted-foreground">{{
                t("automation.run.options")
              }}</Label>
              <div class="grid grid-cols-2 gap-1.5 text-[11px]">
                <label class="flex cursor-pointer items-center gap-2">
                  <input v-model="options.dryRun" type="checkbox" class="accent-[var(--signal)]" />
                  <span>{{ t("automation.run.dryRun") }}</span>
                </label>
                <label class="flex cursor-pointer items-center gap-2">
                  <input v-model="options.verbose" type="checkbox" class="accent-[var(--signal)]" />
                  <span>{{ t("automation.run.verbose") }}</span>
                </label>
                <label class="flex cursor-pointer items-center gap-2">
                  <input
                    v-model="options.autoBecome"
                    type="checkbox"
                    class="accent-[var(--signal)]"
                  />
                  <span>{{ t("automation.run.autoBecome") }}</span>
                </label>
                <label class="flex cursor-pointer items-center gap-2">
                  <input
                    v-model="options.strictVars"
                    type="checkbox"
                    class="accent-[var(--signal)]"
                  />
                  <span>{{ t("automation.run.strictVars") }}</span>
                </label>
                <label class="flex cursor-pointer items-center gap-2">
                  <input v-model="options.diff" type="checkbox" class="accent-[var(--signal)]" />
                  <span>{{ t("automation.run.diff") }}</span>
                </label>
                <label class="flex cursor-pointer items-center gap-2">
                  <input
                    v-model="options.uploadHistory"
                    type="checkbox"
                    class="accent-[var(--signal)]"
                  />
                  <span>{{ t("automation.settings.uploadHistory") }}</span>
                </label>
              </div>
              <p class="text-[10px] text-muted-foreground">{{ t("automation.run.dryRunHint") }}</p>
            </div>

            <p
              v-if="starting"
              class="flex items-center gap-2 rounded-lg border border-warn/25 bg-warn/10 px-3 py-2 text-[11px] text-warn"
            >
              <LoaderCircle class="size-3.5 animate-spin" />
              {{ t("automation.run.busyHint") }}
            </p>
            <p
              v-if="actionError"
              class="rounded-lg border border-error/25 bg-error/10 px-2.5 py-2 text-[11px] text-error"
            >
              {{ actionError }}
            </p>
            <div class="flex items-center gap-2">
              <Button
                size="sm"
                class="h-8 gap-1.5 text-[11.5px]"
                :disabled="running || starting"
                @click="start"
              >
                <LoaderCircle v-if="starting" class="size-3.5 animate-spin" />
                <Play v-else class="size-3.5" />
                {{ starting ? t("automation.run.starting") : t("automation.run.start") }}
              </Button>
              <Button
                v-if="running"
                variant="outline"
                size="sm"
                class="h-8 gap-1.5 border-warn/25 bg-warn/10 text-[11.5px] text-warn"
                @click="stop"
              >
                <CircleStop class="size-3.5" />
                {{ t("automation.run.stop") }}
              </Button>
              <Button
                v-if="currentRunId && !running && run?.historyId"
                variant="outline"
                size="sm"
                class="h-8 gap-1.5 text-[11.5px]"
                @click="viewHistory"
              >
                <History class="size-3.5" />
                {{ t("automation.run.viewHistory") }}
              </Button>
            </div>
          </template>
        </div>

        <div class="flex min-h-[320px] flex-col gap-2 border-t border-hairline p-4 lg:border-t-0">
          <div class="flex items-center justify-between gap-2">
            <span class="text-[11px] font-medium">{{ t("automation.run.logs") }}</span>
            <span class="flex items-center gap-1.5 text-[10.5px] text-muted-foreground">
              <template v-if="run">
                <CheckCircle2 v-if="run.status === 'success'" class="size-3.5 text-signal" />
                <XCircle v-else-if="run.status === 'failed'" class="size-3.5 text-error" />
                <span>{{ statusLabel }}</span>
              </template>
            </span>
          </div>

          <div v-if="hostStates.length" class="flex flex-wrap gap-1.5">
            <span
              v-for="state in hostStates"
              :key="state.host"
              class="numeric inline-flex items-center gap-1 rounded-md border border-hairline bg-well px-1.5 py-0.5 text-[9.5px] text-muted-foreground"
              :title="state.detail ?? ''"
            >
              <span
                class="size-1.5 rounded-full"
                :class="
                  state.state === 'error' || state.state === 'failed'
                    ? 'bg-error'
                    : state.state === 'running' || state.state === 'connecting'
                      ? 'bg-warn animate-pulse'
                      : 'bg-signal'
                "
              />
              {{ state.host }} · {{ state.state }}
            </span>
          </div>

          <pre
            ref="logBox"
            class="scrollbar-thin min-h-[200px] flex-1 overflow-auto whitespace-pre-wrap rounded-lg border border-hairline bg-[#08101a] p-3 font-mono text-[10.5px] leading-relaxed text-[#b7f5d2]"
          ><template v-if="runLogs.length"><span
              v-for="line in runLogs"
              :key="`${line.seq}-${line.timestampMs}`"
              class="block"
              :class="line.level === 'error' ? 'text-error' : line.level === 'debug' ? 'text-muted-foreground' : ''"
            ><span class="mr-1.5 text-[9.5px] text-muted-foreground/70">{{ formatTime(line.timestampMs) }}</span>{{ line.text }}</span></template><span v-else class="text-muted-foreground/70">{{ running ? t("automation.run.noLogs") : t("automation.run.noLogs") }}</span></pre>

          <div
            v-if="run?.result"
            class="rounded-lg border border-hairline bg-well-soft p-2.5 text-[10.5px]"
          >
            <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
              <span class="font-medium">{{ t("automation.run.result") }}</span>
              <span class="numeric text-muted-foreground">
                ok {{ run.result.summary.ok }} / failed {{ run.result.summary.failed }} / changed
                {{ run.result.summary.changed }}
              </span>
            </div>
            <div
              v-for="host in run.result.hosts"
              :key="host.ip"
              class="mt-1.5 border-t border-hairline pt-1.5"
            >
              <p class="numeric font-medium">
                {{ host.ip }}
                <span :class="host.status === 'ok' ? 'text-signal' : 'text-error'">{{
                  host.status
                }}</span>
                <span v-if="host.error" class="text-error"> — {{ host.error }}</span>
              </p>
              <p
                v-for="task in host.tasks.filter((item) => item.error)"
                :key="task.name"
                class="mt-0.5 text-[10px] text-error"
              >
                {{ task.name }}: {{ task.error }}
              </p>
            </div>
          </div>
          <p v-if="run?.status === 'stopped'" class="text-[10px] text-warn">
            {{ t("automation.run.stoppedHint") }}
          </p>
        </div>
      </div>
    </DialogContent>
  </Dialog>
</template>
