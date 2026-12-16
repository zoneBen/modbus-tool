import type {
  HandlerDraft,
  PackageInfo,
  StepActionKind,
  StepDraft,
  TaskCommand,
  TaskDocumentDraft,
  TaskDraft,
  TaskPackageDraft,
} from "@/types/automation";

let uidCounter = 0;

export function createUid(prefix = "uid"): string {
  uidCounter += 1;
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) {
    return `${prefix}-${crypto.randomUUID()}`;
  }
  return `${prefix}-${Date.now().toString(36)}-${uidCounter}`;
}

export interface ActionMeta {
  kind: StepActionKind;
  labelKey: string;
  descriptionKey: string;
}

export const ACTION_META: ActionMeta[] = [
  {
    kind: "run",
    labelKey: "automation.builder.actions.run",
    descriptionKey: "automation.builder.actionHints.run",
  },
  {
    kind: "upload",
    labelKey: "automation.builder.actions.upload",
    descriptionKey: "automation.builder.actionHints.upload",
  },
  {
    kind: "download",
    labelKey: "automation.builder.actions.download",
    descriptionKey: "automation.builder.actionHints.download",
  },
  {
    kind: "wait_for",
    labelKey: "automation.builder.actions.wait_for",
    descriptionKey: "automation.builder.actionHints.wait_for",
  },
  {
    kind: "kill_process",
    labelKey: "automation.builder.actions.kill_process",
    descriptionKey: "automation.builder.actionHints.kill_process",
  },
  {
    kind: "template",
    labelKey: "automation.builder.actions.template",
    descriptionKey: "automation.builder.actionHints.template",
  },
  {
    kind: "lineinfile",
    labelKey: "automation.builder.actions.lineinfile",
    descriptionKey: "automation.builder.actionHints.lineinfile",
  },
  {
    kind: "set_fact",
    labelKey: "automation.builder.actions.set_fact",
    descriptionKey: "automation.builder.actionHints.set_fact",
  },
  {
    kind: "assert",
    labelKey: "automation.builder.actions.assert",
    descriptionKey: "automation.builder.actionHints.assert",
  },
  {
    kind: "flush_handlers",
    labelKey: "automation.builder.actions.flush_handlers",
    descriptionKey: "automation.builder.actionHints.flush_handlers",
  },
  {
    kind: "join",
    labelKey: "automation.builder.actions.join",
    descriptionKey: "automation.builder.actionHints.join",
  },
];

export function defaultStep(action: StepActionKind): StepDraft {
  const step: StepDraft = {
    uid: createUid("step"),
    name: "",
    action,
    ifExpr: action === "if" ? "env == 'dev'" : "",
    thenSteps: [],
    elseSteps: [],
    run: action === "run" ? "echo hello" : "",
    uploadSrc: "./file",
    uploadDst: "/tmp/file",
    downloadSrc: "/var/log/app.log",
    downloadDst: "./app.log",
    waitMode: "file",
    waitFile: "/tmp/done",
    waitProcess: "nginx",
    waitCommand: "systemctl is-active nginx",
    waitJob: "",
    waitContains: "done",
    waitContainsAny: "",
    waitRegex: "",
    waitExpectRc: "0",
    waitState: "",
    waitTimeout: "60",
    waitInterval: "2",
    killPattern: "old_process",
    killSignal: "TERM",
    templateSrc: "",
    templateContent: "",
    templateDst: "/etc/app/config.yaml",
    templateOwner: "",
    templateGroup: "",
    templateMode: "",
    templateBackup: false,
    templateValidate: "",
    linePath: "/etc/app/config.conf",
    lineLine: "",
    lineRegexp: "",
    lineState: "present",
    lineInsertAfter: "",
    lineCreate: false,
    lineBackup: false,
    lineOwner: "",
    lineGroup: "",
    lineMode: "",
    factRows: [{ key: "app_dir", type: "string", value: "/opt/app" }],
    assertThat: "",
    assertFailMsg: "",
    background: false,
    job: "",
    async: false,
    join: false,
    raw: false,
    register: "",
    cwd: "",
    become: false,
    creates: "",
    removes: "",
    ignoreErrors: false,
    retries: "",
    retryDelay: "",
    timeout: "",
    until: "",
    changedWhen: "",
    failedWhen: "",
    loopMode: "none",
    loopExpr: "",
    loopList: "",
    loopVar: "",
    notify: "",
    flushHandlers: false,
  };
  if (action === "if") {
    step.thenSteps = [defaultStep("run")];
  }
  return step;
}

export function defaultTask(mode: TaskDraft["mode"] = "steps"): TaskDraft {
  return {
    uid: createUid("task"),
    name: mode === "condition" ? "条件任务" : mode === "run" ? "命令任务" : "新任务",
    tags: "",
    mode,
    condition: mode === "condition" ? "env == 'dev'" : "",
    steps: mode === "steps" ? [defaultStep("run")] : [],
    thenSteps: mode === "condition" ? [defaultStep("run")] : [],
    elseSteps: [],
    onFailure: [],
    run: mode === "run" ? "echo hello" : "",
    raw: false,
    become: false,
    serial: "",
    notify: "",
  };
}

export function defaultHandler(): HandlerDraft {
  return {
    uid: createUid("handler"),
    name: "restart-service",
    run: "",
    raw: false,
    steps: [defaultStep("run")],
  };
}

export function defaultDocument(): TaskDocumentDraft {
  return {
    delims: "",
    vars: [],
    handlers: [],
    tasks: [defaultTask("steps")],
  };
}

export function defaultPackageInfo(): PackageInfo {
  return {
    id: "",
    taskCode: "my-task",
    name: "新任务",
    author: "",
    downloadUrl: "",
    taskType: "custom",
    version: "v1.0",
    description: "",
  };
}

export function defaultCommand(): TaskCommand {
  return {
    name: "执行任务",
    taskFile: "task.yaml",
    description: "",
    params: [],
  };
}

export function defaultPackageDraft(): TaskPackageDraft {
  const command = defaultCommand();
  return {
    info: defaultPackageInfo(),
    commands: [command],
    documents: { [command.taskFile]: defaultDocument() },
    extraFiles: {},
    infoText: "",
    version: "v1.0",
  };
}
