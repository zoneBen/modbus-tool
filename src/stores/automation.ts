import { defineStore } from "pinia";
import { reactive, ref } from "vue";
import { ipc } from "@/lib/ipc";
import { useSettingsStore } from "./settings";
import type {
  AnnouncementItem,
  AutomationDoneEvent,
  AutomationLogEvent,
  AutomationProject,
  AutomationProjectInput,
  AutomationStateEvent,
  HistoryPage,
  HistoryRecord,
  HostAuditRecord,
  HostRunState,
  PackageSource,
  RunInfo,
  RunSummary,
  RunTaskInput,
  TaskGroup,
  TaskSaved,
} from "@/types/automation";

export interface RunLogLine {
  host: string;
  seq: number;
  level: string;
  text: string;
  timestampMs: number;
}

export interface ActiveRun {
  runId: string;
  status: string;
  taskCode: string;
  md5: string;
  command: string;
  startedAtMs: number;
  logs: RunLogLine[];
  hosts: HostRunState[];
  result?: RunSummary;
  historyId?: string;
}

const MAX_LOG_LINES = 20_000;

export const useAutomationStore = defineStore("automation", () => {
  const taskGroups = ref<TaskGroup[]>([]);
  const remoteError = ref<string | null>(null);
  const tasksLoading = ref(false);
  const projects = ref<AutomationProject[]>([]);
  const history = ref<HistoryRecord[]>([]);
  const historyTotal = ref(0);
  const historyPage = ref(1);
  const historySize = ref(20);
  const announcements = ref<AnnouncementItem[]>([]);
  const announcementsError = ref<string | null>(null);
  const activeRunId = ref<string | null>(null);
  const runs = reactive<Record<string, ActiveRun>>({});
  let initialized = false;

  function ensureRun(info: Partial<ActiveRun> & { runId: string }): ActiveRun {
    if (!runs[info.runId]) {
      runs[info.runId] = {
        runId: info.runId,
        status: info.status ?? "pending",
        taskCode: info.taskCode ?? "",
        md5: info.md5 ?? "",
        command: info.command ?? "",
        startedAtMs: info.startedAtMs ?? Date.now(),
        logs: [],
        hosts: [],
      };
    }
    return runs[info.runId];
  }

  function applyLog(event: AutomationLogEvent): void {
    const run = ensureRun({ runId: event.runId });
    if (run.logs.length >= MAX_LOG_LINES) {
      run.logs.splice(0, run.logs.length - MAX_LOG_LINES + 1);
    }
    run.logs.push({
      host: event.host,
      seq: event.seq,
      level: event.level,
      text: event.text,
      timestampMs: event.timestampMs,
    });
  }

  function applyState(event: AutomationStateEvent): void {
    const run = ensureRun({ runId: event.runId });
    run.status = event.status;
    if (event.hosts.length) {
      const merged = new Map(run.hosts.map((host) => [host.host, host]));
      for (const host of event.hosts) merged.set(host.host, host);
      run.hosts = Array.from(merged.values());
    }
  }

  function applyDone(event: AutomationDoneEvent): void {
    const run = ensureRun({ runId: event.runId });
    run.status = event.status;
    run.result = event.result;
    run.historyId = event.historyId;
  }

  async function init(): Promise<void> {
    if (initialized) return;
    initialized = true;
    await ipc.on("automation:log", applyLog);
    await ipc.on("automation:state", applyState);
    await ipc.on("automation:done", applyDone);
    await ipc.on("automation:tasks_changed", () => {
      void refreshTasks(useSettingsStore().automationServerUrl);
    });
    try {
      const active = await ipc.automationRunsList();
      for (const info of active) {
        const run = ensureRun({
          runId: info.runId,
          status: info.status,
          taskCode: info.taskCode,
          md5: info.md5,
          command: info.command,
          startedAtMs: info.startedAtMs,
        });
        if (!activeRunId.value) activeRunId.value = run.runId;
      }
    } catch {
      // ignore restoration errors
    }
  }

  async function refreshTasks(serverUrl: string): Promise<void> {
    tasksLoading.value = true;
    try {
      const result = await ipc.automationTasksList(serverUrl);
      taskGroups.value = result.groups;
      remoteError.value = result.remoteError;
    } catch (cause: unknown) {
      remoteError.value = cause instanceof Error ? cause.message : String(cause);
    } finally {
      tasksLoading.value = false;
    }
  }

  async function downloadTask(
    serverUrl: string,
    taskCode: string,
    md5?: string | null,
  ): Promise<TaskSaved> {
    const saved = await ipc.automationTaskDownload(serverUrl, taskCode, md5 ?? null);
    await refreshTasks(serverUrl);
    return saved;
  }

  async function deleteLocalTask(serverUrl: string, taskCode: string, md5: string): Promise<void> {
    await ipc.automationTaskDeleteLocal(taskCode, md5);
    await refreshTasks(serverUrl);
  }

  async function importTaskZip(serverUrl: string, zipPath: string): Promise<TaskSaved> {
    const saved = await ipc.automationTaskImportZip(zipPath);
    await refreshTasks(serverUrl);
    return saved;
  }

  async function exportTaskZip(taskCode: string, md5: string, zipPath: string): Promise<void> {
    await ipc.automationTaskExportZip(taskCode, md5, zipPath);
  }

  async function loadTaskSource(taskCode: string, md5: string): Promise<PackageSource> {
    return ipc.automationTaskLoadSource(taskCode, md5);
  }

  async function saveTaskSource(source: PackageSource): Promise<TaskSaved> {
    return ipc.automationTaskSave(source);
  }

  async function validateTaskYaml(yaml: string): Promise<void> {
    await ipc.automationTaskValidate(yaml);
  }

  async function refreshProjects(): Promise<void> {
    projects.value = await ipc.automationProjectsList();
  }

  async function createProject(input: AutomationProjectInput): Promise<AutomationProject> {
    const project = await ipc.automationProjectCreate(input);
    await refreshProjects();
    return project;
  }

  async function updateProject(
    id: string,
    input: AutomationProjectInput,
  ): Promise<AutomationProject> {
    const project = await ipc.automationProjectUpdate(id, input);
    await refreshProjects();
    return project;
  }

  async function deleteProject(id: string): Promise<void> {
    await ipc.automationProjectDelete(id);
    await refreshProjects();
  }

  async function refreshHistory(
    options: { projectId?: string; taskCode?: string; page?: number; size?: number } = {},
  ): Promise<HistoryPage> {
    const page = options.page ?? historyPage.value;
    const size = options.size ?? historySize.value;
    const result = await ipc.automationHistoryList(
      options.projectId ?? null,
      options.taskCode ?? null,
      page,
      size,
    );
    history.value = result.data;
    historyTotal.value = result.total;
    historyPage.value = result.page;
    historySize.value = result.size;
    return result;
  }

  async function getHistory(historyId: string): Promise<HistoryRecord> {
    return ipc.automationHistoryDetail(historyId);
  }

  async function deleteHistory(historyId: string): Promise<void> {
    await ipc.automationHistoryDelete(historyId);
    await refreshHistory();
  }

  async function historyHostLogs(historyId: string): Promise<Record<string, string>> {
    return ipc.automationHistoryHostLogs(historyId);
  }

  async function exportHistoryPackage(historyId: string, zipPath: string): Promise<void> {
    await ipc.automationHistoryExportPackage(historyId, zipPath);
  }

  async function retryHistoryUpload(historyId: string, serverUrl: string): Promise<void> {
    await ipc.automationHistoryRetryUpload(historyId, serverUrl);
  }

  async function hostAudit(
    historyId?: string | null,
    hostIp?: string | null,
    limit = 500,
  ): Promise<HostAuditRecord[]> {
    return ipc.automationHostAudit(historyId ?? null, hostIp ?? null, limit);
  }

  async function refreshAnnouncements(serverUrl: string): Promise<void> {
    announcementsError.value = null;
    try {
      const payload = (await ipc.automationAnnouncements(serverUrl)) as {
        data?: AnnouncementItem[];
      };
      announcements.value = Array.isArray(payload?.data) ? payload.data : [];
    } catch (cause: unknown) {
      announcementsError.value = cause instanceof Error ? cause.message : String(cause);
      announcements.value = [];
    }
  }

  async function startRun(input: RunTaskInput): Promise<RunInfo> {
    const info = await ipc.automationRun(input);
    ensureRun({
      runId: info.runId,
      status: info.status,
      taskCode: info.taskCode,
      md5: info.md5,
      command: info.command,
      startedAtMs: info.startedAtMs,
    });
    activeRunId.value = info.runId;
    return info;
  }

  async function stopRun(runId: string): Promise<void> {
    await ipc.automationStop(runId);
  }

  function setActiveRun(runId: string | null): void {
    activeRunId.value = runId;
  }

  function activeRun(): ActiveRun | null {
    return activeRunId.value ? (runs[activeRunId.value] ?? null) : null;
  }

  return {
    taskGroups,
    remoteError,
    tasksLoading,
    projects,
    history,
    historyTotal,
    historyPage,
    historySize,
    announcements,
    announcementsError,
    activeRunId,
    runs,
    init,
    applyLog,
    applyState,
    applyDone,
    refreshTasks,
    downloadTask,
    deleteLocalTask,
    importTaskZip,
    exportTaskZip,
    loadTaskSource,
    saveTaskSource,
    validateTaskYaml,
    refreshProjects,
    createProject,
    updateProject,
    deleteProject,
    refreshHistory,
    getHistory,
    deleteHistory,
    historyHostLogs,
    exportHistoryPackage,
    retryHistoryUpload,
    hostAudit,
    refreshAnnouncements,
    startRun,
    stopRun,
    setActiveRun,
    activeRun,
  };
});
