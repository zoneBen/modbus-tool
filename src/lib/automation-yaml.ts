import { parse as parseYaml, stringify as stringifyYaml } from "yaml";
import type {
  CommandParam,
  FactRowDraft,
  HandlerDraft,
  PackageInfo,
  PackageSource,
  StepDraft,
  TaskCommand,
  TaskDocumentDraft,
  TaskDraft,
  TaskPackageDraft,
  VarRowDraft,
} from "@/types/automation";
import {
  createUid,
  defaultCommand,
  defaultDocument,
  defaultPackageDraft,
  defaultPackageInfo,
  defaultStep,
  defaultTask,
} from "./automation-templates";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function str(value: unknown): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  return "";
}

function numText(value: unknown): string {
  if (typeof value === "number" && Number.isFinite(value)) return String(value);
  if (typeof value === "string" && value.trim() !== "") return value.trim();
  return "";
}

function splitList(value: string): string[] {
  return value
    .split(/[,\s]+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

function parseFactRows(value: unknown): FactRowDraft[] {
  if (!isRecord(value)) return [];
  return Object.entries(value).map(([key, raw]) => {
    if (typeof raw === "boolean") return { key, type: "boolean", value: String(raw) };
    if (typeof raw === "number") return { key, type: "number", value: String(raw) };
    return { key, type: "string", value: str(raw) };
  });
}

function parseStep(raw: unknown): StepDraft {
  const step = defaultStep("run");
  if (!isRecord(raw)) return step;
  step.name = str(raw.name);
  step.register = str(raw.register);
  step.cwd = str(raw.cwd);
  step.become = raw.become === true;
  step.background = raw.background === true;
  step.job = str(raw.job);
  step.async = raw.async === true;
  step.join = raw.join === true;
  step.raw = raw.raw === true;
  step.creates = str(raw.creates);
  step.removes = str(raw.removes);
  step.ignoreErrors = raw.ignore_errors === true;
  step.retries = numText(raw.retries);
  step.retryDelay = numText(raw.retry_delay);
  step.timeout = numText(raw.timeout);
  step.until = str(raw.until);
  step.changedWhen = str(raw.changed_when);
  step.failedWhen = str(raw.failed_when);
  step.loopVar = str(raw.loop_var);
  step.notify = Array.isArray(raw.notify) ? raw.notify.map(String).join(", ") : str(raw.notify);
  step.flushHandlers = raw.flush_handlers === true;

  if (typeof raw.loop === "string") {
    step.loopMode = "expr";
    step.loopExpr = raw.loop;
  } else if (Array.isArray(raw.loop)) {
    step.loopMode = "list";
    step.loopList = raw.loop.map((item) => str(item)).join("\n");
  }

  if (raw.if !== undefined) {
    step.action = "if";
    step.ifExpr = str(raw.if);
    step.thenSteps = Array.isArray(raw.then) ? raw.then.map(parseStep) : [];
    step.elseSteps = Array.isArray(raw.else) ? raw.else.map(parseStep) : [];
  } else if (raw.run !== undefined) {
    step.action = "run";
    step.run = str(raw.run);
  } else if (isRecord(raw.upload)) {
    step.action = "upload";
    step.uploadSrc = str(raw.upload.src);
    step.uploadDst = str(raw.upload.dst);
  } else if (isRecord(raw.download)) {
    step.action = "download";
    step.downloadSrc = str(raw.download.src);
    step.downloadDst = str(raw.download.dst);
  } else if (isRecord(raw.wait_for)) {
    step.action = "wait_for";
    const wait = raw.wait_for;
    if (wait.job !== undefined) step.waitMode = "job";
    else if (wait.process !== undefined) step.waitMode = "process";
    else if (wait.command !== undefined) step.waitMode = "command";
    else step.waitMode = "file";
    step.waitFile = str(wait.file);
    step.waitProcess = str(wait.process);
    step.waitCommand = str(wait.command);
    step.waitJob = str(wait.job);
    step.waitContains = str(wait.contains);
    step.waitContainsAny = Array.isArray(wait.contains_any)
      ? wait.contains_any.map(String).join("\n")
      : "";
    step.waitRegex = str(wait.regex);
    step.waitExpectRc = wait.expect_rc !== undefined ? numText(wait.expect_rc) : "";
    step.waitState = wait.state === "absent" ? "absent" : wait.state === "present" ? "present" : "";
    step.waitTimeout = numText(wait.timeout);
    step.waitInterval = numText(wait.interval);
  } else if (isRecord(raw.kill_process)) {
    step.action = "kill_process";
    step.killPattern = str(raw.kill_process.pattern);
    step.killSignal = str(raw.kill_process.signal);
  } else if (isRecord(raw.template)) {
    step.action = "template";
    step.templateSrc = str(raw.template.src);
    step.templateContent = str(raw.template.content);
    step.templateDst = str(raw.template.dst);
    step.templateOwner = str(raw.template.owner);
    step.templateGroup = str(raw.template.group);
    step.templateMode = str(raw.template.mode);
    step.templateBackup = raw.template.backup === true;
    step.templateValidate = str(raw.template.validate);
  } else if (isRecord(raw.lineinfile)) {
    step.action = "lineinfile";
    const line = raw.lineinfile;
    step.linePath = str(line.path);
    step.lineLine = str(line.line);
    step.lineRegexp = str(line.regexp);
    step.lineState = line.state === "absent" ? "absent" : "present";
    step.lineInsertAfter = str(line.insertafter);
    step.lineCreate = line.create === true;
    step.lineBackup = line.backup === true;
    step.lineOwner = str(line.owner);
    step.lineGroup = str(line.group);
    step.lineMode = str(line.mode);
  } else if (isRecord(raw.set_fact)) {
    step.action = "set_fact";
    step.factRows = parseFactRows(raw.set_fact);
  } else if (isRecord(raw.assert)) {
    step.action = "assert";
    step.assertThat = str(raw.assert.that);
    step.assertFailMsg = str(raw.assert.fail_msg);
  } else if (raw.flush_handlers === true) {
    step.action = "flush_handlers";
  } else if (raw.join === true) {
    step.action = "join";
  }
  return step;
}

function parseHandler(raw: unknown): HandlerDraft {
  const handler: HandlerDraft = {
    uid: createUid("handler"),
    name: "",
    run: "",
    raw: false,
    steps: [],
  };
  if (!isRecord(raw)) return handler;
  handler.name = str(raw.name);
  handler.run = str(raw.run);
  handler.raw = raw.raw === true;
  handler.steps = Array.isArray(raw.steps) ? raw.steps.map(parseStep) : [];
  return handler;
}

function parseTask(raw: unknown): TaskDraft {
  const task = defaultTask("steps");
  if (!isRecord(raw)) return task;
  task.name = str(raw.name);
  task.tags = Array.isArray(raw.tags) ? raw.tags.map(String).join(", ") : str(raw.tags);
  task.become = raw.become === true;
  task.raw = raw.raw === true;
  task.serial = numText(raw.serial);
  task.notify = Array.isArray(raw.notify) ? raw.notify.map(String).join(", ") : str(raw.notify);
  task.onFailure = Array.isArray(raw.on_failure) ? raw.on_failure.map(parseStep) : [];
  if (raw.condition !== undefined) {
    task.mode = "condition";
    task.condition = str(raw.condition);
    task.thenSteps = Array.isArray(raw.then) ? raw.then.map(parseStep) : [];
    task.elseSteps = Array.isArray(raw.else) ? raw.else.map(parseStep) : [];
    task.steps = [];
    task.run = "";
  } else if (raw.run !== undefined && raw.steps === undefined) {
    task.mode = "run";
    task.run = str(raw.run);
    task.steps = [];
    task.thenSteps = [];
    task.elseSteps = [];
  } else {
    task.mode = "steps";
    task.steps = Array.isArray(raw.steps) ? raw.steps.map(parseStep) : [];
    task.thenSteps = [];
    task.elseSteps = [];
    task.run = "";
  }
  return task;
}

function parseDocument(yamlText: string): TaskDocumentDraft {
  const parsed = parseYaml(yamlText);
  if (!isRecord(parsed)) {
    throw new Error("任务脚本必须是 YAML 映射（包含 tasks）");
  }
  const doc: TaskDocumentDraft = {
    delims: parsed.delims === "go" ? "go" : parsed.delims === "dollar" ? "dollar" : "",
    vars: [],
    handlers: [],
    tasks: [],
  };
  if (isRecord(parsed.vars)) {
    doc.vars = Object.entries(parsed.vars).map(([key, raw]) => {
      if (typeof raw === "boolean") return { key, type: "boolean", value: String(raw) };
      if (typeof raw === "number") return { key, type: "number", value: String(raw) };
      return {
        key,
        type: "string",
        value: typeof raw === "string" ? raw : JSON.stringify(raw ?? ""),
      };
    });
  }
  doc.handlers = Array.isArray(parsed.handlers) ? parsed.handlers.map(parseHandler) : [];
  doc.tasks = Array.isArray(parsed.tasks) ? parsed.tasks.map(parseTask) : [];
  if (!doc.tasks.length) doc.tasks = [defaultTask("steps")];
  return doc;
}

function serializeFactValue(row: FactRowDraft): unknown {
  if (row.type === "boolean") return row.value.trim().toLowerCase() === "true";
  if (row.type === "number") {
    const parsed = Number(row.value);
    return Number.isFinite(parsed) ? parsed : row.value;
  }
  return row.value;
}

function serializeVarValue(row: VarRowDraft): unknown {
  if (row.type === "boolean") return row.value.trim().toLowerCase() === "true";
  if (row.type === "number") {
    const parsed = Number(row.value);
    return Number.isFinite(parsed) ? parsed : row.value;
  }
  return row.value;
}

function setIfText(target: Record<string, unknown>, key: string, value: string): void {
  if (value.trim() !== "") target[key] = value;
}

function setIfNumber(target: Record<string, unknown>, key: string, value: string): void {
  if (value.trim() === "") return;
  const parsed = Number(value);
  target[key] = Number.isFinite(parsed) ? parsed : value;
}

function serializeStep(step: StepDraft): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  setIfText(out, "name", step.name);

  switch (step.action) {
    case "if":
      out.if = step.ifExpr;
      out.then = step.thenSteps.map(serializeStep);
      if (step.elseSteps.length) out.else = step.elseSteps.map(serializeStep);
      break;
    case "run":
      out.run = step.run;
      if (step.background) out.background = true;
      setIfText(out, "job", step.job);
      if (step.async) out.async = true;
      if (step.raw) out.raw = true;
      break;
    case "upload":
      out.upload = { src: step.uploadSrc, dst: step.uploadDst };
      break;
    case "download":
      out.download = { src: step.downloadSrc, dst: step.downloadDst };
      break;
    case "wait_for": {
      const wait: Record<string, unknown> = {};
      if (step.waitMode === "file") {
        wait.file = step.waitFile;
        if (step.waitRegex.trim()) {
          wait.regex = step.waitRegex;
        } else if (step.waitContainsAny.trim()) {
          wait.contains_any = step.waitContainsAny
            .split("\n")
            .map((line) => line.trim())
            .filter(Boolean);
        } else {
          wait.contains = step.waitContains;
        }
      } else if (step.waitMode === "process") {
        wait.process = step.waitProcess;
        if (step.waitState) wait.state = step.waitState;
      } else if (step.waitMode === "command") {
        wait.command = step.waitCommand;
        setIfNumber(wait, "expect_rc", step.waitExpectRc);
      } else {
        wait.job = step.waitJob;
        if (step.waitState) wait.state = step.waitState;
        if (step.waitExpectRc.trim() !== "") setIfNumber(wait, "expect_rc", step.waitExpectRc);
      }
      setIfNumber(wait, "timeout", step.waitTimeout);
      setIfNumber(wait, "interval", step.waitInterval);
      out.wait_for = wait;
      break;
    }
    case "kill_process": {
      const kill: Record<string, unknown> = { pattern: step.killPattern };
      setIfText(kill, "signal", step.killSignal);
      out.kill_process = kill;
      break;
    }
    case "template": {
      const template: Record<string, unknown> = {};
      if (step.templateSrc.trim()) template.src = step.templateSrc;
      else template.content = step.templateContent;
      template.dst = step.templateDst;
      setIfText(template, "owner", step.templateOwner);
      setIfText(template, "group", step.templateGroup);
      setIfText(template, "mode", step.templateMode);
      if (step.templateBackup) template.backup = true;
      setIfText(template, "validate", step.templateValidate);
      out.template = template;
      break;
    }
    case "lineinfile": {
      const line: Record<string, unknown> = { path: step.linePath };
      setIfText(line, "line", step.lineLine);
      setIfText(line, "regexp", step.lineRegexp);
      if (step.lineState === "absent") line.state = "absent";
      setIfText(line, "insertafter", step.lineInsertAfter);
      if (step.lineCreate) line.create = true;
      if (step.lineBackup) line.backup = true;
      setIfText(line, "owner", step.lineOwner);
      setIfText(line, "group", step.lineGroup);
      setIfText(line, "mode", step.lineMode);
      out.lineinfile = line;
      break;
    }
    case "set_fact": {
      const facts: Record<string, unknown> = {};
      for (const row of step.factRows) {
        if (!row.key.trim()) continue;
        facts[row.key.trim()] = serializeFactValue(row);
      }
      out.set_fact = facts;
      break;
    }
    case "assert": {
      const assertion: Record<string, unknown> = { that: step.assertThat };
      setIfText(assertion, "fail_msg", step.assertFailMsg);
      out.assert = assertion;
      break;
    }
    case "flush_handlers":
      out.flush_handlers = true;
      break;
    case "join":
      out.join = true;
      break;
  }

  if (step.action !== "if") {
    setIfText(out, "register", step.register);
    setIfText(out, "cwd", step.cwd);
    if (step.become) out.become = true;
    setIfText(out, "creates", step.creates);
    setIfText(out, "removes", step.removes);
    if (step.ignoreErrors) out.ignore_errors = true;
    setIfNumber(out, "retries", step.retries);
    setIfNumber(out, "retry_delay", step.retryDelay);
    setIfNumber(out, "timeout", step.timeout);
    setIfText(out, "until", step.until);
    setIfText(out, "changed_when", step.changedWhen);
    setIfText(out, "failed_when", step.failedWhen);
    if (step.loopMode === "expr" && step.loopExpr.trim() !== "") {
      out.loop = step.loopExpr;
    } else if (step.loopMode === "list") {
      out.loop = step.loopList
        .split("\n")
        .map((line) => line.trim())
        .filter(Boolean);
    }
    setIfText(out, "loop_var", step.loopVar);
    const notify = splitList(step.notify);
    if (notify.length) out.notify = notify;
  }
  return out;
}

function serializeHandler(handler: HandlerDraft): Record<string, unknown> {
  const out: Record<string, unknown> = { name: handler.name };
  if (handler.run.trim()) {
    out.run = handler.run;
    if (handler.raw) out.raw = true;
  } else {
    out.steps = handler.steps.map(serializeStep);
  }
  return out;
}

function serializeTask(task: TaskDraft): Record<string, unknown> {
  const out: Record<string, unknown> = { name: task.name };
  const tags = splitList(task.tags);
  if (tags.length) out.tags = tags;
  if (task.mode === "condition") {
    out.condition = task.condition;
    out.then = task.thenSteps.map(serializeStep);
    if (task.elseSteps.length) out.else = task.elseSteps.map(serializeStep);
  } else if (task.mode === "run") {
    out.run = task.run;
    if (task.raw) out.raw = true;
  } else {
    out.steps = task.steps.map(serializeStep);
  }
  if (task.become) out.become = true;
  if (task.onFailure.length) out.on_failure = task.onFailure.map(serializeStep);
  setIfNumber(out, "serial", task.serial);
  const notify = splitList(task.notify);
  if (notify.length) out.notify = notify;
  return out;
}

export function serializeTaskDocument(doc: TaskDocumentDraft): string {
  const root: Record<string, unknown> = {};
  const vars: Record<string, unknown> = {};
  for (const row of doc.vars) {
    if (!row.key.trim()) continue;
    vars[row.key.trim()] = serializeVarValue(row);
  }
  if (Object.keys(vars).length) root.vars = vars;
  if (doc.delims) root.delims = doc.delims;
  if (doc.handlers.length) root.handlers = doc.handlers.map(serializeHandler);
  root.tasks = doc.tasks.map(serializeTask);
  return stringifyYaml(root, { lineWidth: 0 });
}

function parsePackageInfo(source: PackageSource): PackageInfo {
  return {
    id: source.info.id ?? "",
    taskCode: source.info.taskCode ?? "",
    name: source.info.name ?? "",
    author: source.info.author ?? "",
    downloadUrl: source.info.downloadUrl ?? "",
    taskType: source.info.taskType ?? "",
    version: source.info.version ?? "",
    description: source.info.description ?? "",
  };
}

function parseParam(raw: Partial<CommandParam>): CommandParam {
  return {
    name: raw.name ?? "",
    code: raw.code ?? "",
    type:
      raw.type === "number" || raw.type === "boolean" || raw.type === "enum" || raw.type === "file"
        ? raw.type
        : "string",
    enumValues: raw.enumValues,
    default: raw.default ?? "",
    required: Boolean(raw.required),
    description: raw.description ?? "",
    min: typeof raw.min === "number" ? raw.min : undefined,
    max: typeof raw.max === "number" ? raw.max : undefined,
  };
}

export function sourceToDraft(source: PackageSource): TaskPackageDraft {
  const info = parsePackageInfo(source);
  const version = source.version || info.version || "v1.0";
  if (!info.version) info.version = version;
  const commands: TaskCommand[] = (source.commands ?? []).map((command) => ({
    name: command.name ?? "",
    taskFile: command.taskFile ?? "",
    description: command.description ?? "",
    params: (command.params ?? []).map((param) => parseParam(param ?? {})),
  }));
  if (!commands.length) {
    commands.push(defaultCommand());
  }
  const documents: Record<string, TaskDocumentDraft> = {};
  const commandFiles = new Set(commands.map((command) => command.taskFile));
  for (const command of commands) {
    const yaml = source.files?.[command.taskFile];
    if (yaml !== undefined) {
      documents[command.taskFile] = parseDocument(yaml);
    } else {
      documents[command.taskFile] = defaultDocument();
    }
  }
  const extraFiles: Record<string, string> = {};
  for (const [name, content] of Object.entries(source.files ?? {})) {
    if (!commandFiles.has(name)) extraFiles[name] = content;
  }
  return {
    info,
    commands,
    documents,
    extraFiles,
    infoText: source.infoText ?? "",
    version,
    baseTaskCode: source.baseTaskCode,
    baseMd5: source.baseMd5,
  };
}

export function buildPackageSource(draft: TaskPackageDraft): PackageSource {
  const commands = draft.commands.map((command) => ({
    name: command.name,
    taskFile: command.taskFile,
    description: command.description,
    params: command.params.map((param) => ({
      name: param.name,
      code: param.code,
      type: param.type,
      enumValues: param.enumValues,
      default: param.default,
      required: param.required,
      description: param.description,
      min: param.min,
      max: param.max,
    })),
  }));
  const files: Record<string, string> = {};
  for (const command of commands) {
    const doc = draft.documents[command.taskFile] ?? defaultDocument();
    files[command.taskFile] = serializeTaskDocument(doc);
  }
  for (const [name, content] of Object.entries(draft.extraFiles)) {
    if (!(name in files)) files[name] = content;
  }
  const info: PackageInfo = {
    ...draft.info,
    id: draft.info.id.trim() || draft.info.taskCode.trim(),
    version: draft.info.version.trim() || draft.version.trim() || "v1.0",
  };
  return {
    info,
    commands,
    files,
    infoText: draft.infoText,
    version: draft.version.trim() || info.version,
    baseTaskCode: draft.baseTaskCode,
    baseMd5: draft.baseMd5,
  };
}

export { defaultPackageDraft, defaultPackageInfo };
