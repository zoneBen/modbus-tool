export interface AutomationHostInput {
  profileId: string;
  name: string;
  ip: string;
  port: number;
  username: string;
  auth: "password" | "key";
  password?: string;
  keyPath?: string;
  keyPassphrase?: string;
  code: string;
}

export interface AutomationProjectHost {
  profileId: string;
  name: string;
  ip: string;
  port: number;
  username: string;
  auth: "password" | "key";
  keyPath: string;
  code: string;
}

export interface AutomationProject {
  id: string;
  name: string;
  soft: string;
  os: string;
  arch: string;
  createdAtMs: number;
  hosts: AutomationProjectHost[];
}

export interface AutomationProjectInput {
  name: string;
  soft: string;
  os: string;
  arch: string;
  hosts: AutomationHostInput[];
}

export interface TaskVersion {
  id: string;
  taskCode: string;
  name: string;
  author: string;
  downloadUrl: string;
  taskType: string;
  md5: string;
  createdAt: number;
  version: string;
  status: "downloaded" | "upgradable" | "not_downloaded" | "local_only";
  localPath?: string;
  localVersion?: string;
  remoteVersion?: string;
}

export interface TaskGroup {
  taskCode: string;
  name: string;
  versions: TaskVersion[];
}

export interface TaskList {
  groups: TaskGroup[];
  remoteError: string | null;
}

export interface PackageInfo {
  id: string;
  taskCode: string;
  name: string;
  author: string;
  downloadUrl: string;
  taskType: string;
  version: string;
  description: string;
}

export interface CommandParam {
  name: string;
  code: string;
  type: "string" | "number" | "boolean" | "enum" | "file";
  enumValues?: string;
  default: unknown;
  required: boolean;
  description: string;
  min?: number;
  max?: number;
}

export interface TaskCommand {
  name: string;
  taskFile: string;
  description: string;
  params: CommandParam[];
}

export interface PackageSource {
  info: PackageInfo;
  commands: TaskCommand[];
  files: Record<string, string>;
  infoText: string;
  version: string;
  baseTaskCode?: string;
  baseMd5?: string;
}

export interface TaskSaved {
  taskCode: string;
  md5: string;
  version: string;
  name: string;
}

export interface HistoryRecord {
  historyId: string;
  projectId: string;
  projectName: string;
  taskCode: string;
  taskName: string;
  md5: string;
  command: string;
  params: Record<string, string>;
  outputLog: string;
  selectedHosts: string[];
  status: "running" | "success" | "failed" | "stopped" | string;
  startedAtMs: number;
  finishedAtMs: number;
  logUploaded: boolean;
  result: RunSummary;
}

export interface HistoryPage {
  data: HistoryRecord[];
  total: number;
  page: number;
  size: number;
}

export interface StepReport {
  index: number;
  label: string;
  status: string;
  reason?: string;
  stdoutTail?: string;
  error?: string;
}

export interface TaskReport {
  name: string;
  status: string;
  reason?: string;
  ok: number;
  changed: number;
  skipped: number;
  ignored: number;
  failed: number;
  error?: string;
  steps?: StepReport[];
}

export interface HostReport {
  ip: string;
  code?: string;
  status: string;
  changed: number;
  logFile?: string;
  error?: string;
  tasks: TaskReport[];
}

export interface RunSummary {
  schema: string;
  summary: {
    hosts: number;
    ok: number;
    failed: number;
    changed: number;
  };
  hosts: HostReport[];
}

export interface RunTaskInput {
  taskCode: string;
  md5: string;
  command: string;
  params: Record<string, string>;
  hosts: AutomationHostInput[];
  projectId?: string;
  projectName?: string;
  projectSoft?: string;
  projectOs?: string;
  projectArch?: string;
  dryRun?: boolean;
  verbose?: boolean;
  strictVars?: boolean;
  autoBecome?: boolean;
  diff?: boolean;
  tags?: string[];
  startAt?: number | null;
  concurrency?: number;
  serial?: number;
  serialPause?: number;
  connectTimeoutSecs?: number;
  uploadHistory?: boolean;
  serverUrl?: string;
}

export interface RunInfo {
  runId: string;
  status: string;
  taskCode: string;
  md5: string;
  command: string;
  startedAtMs: number;
}

export interface AutomationLogEvent {
  runId: string;
  host: string;
  seq: number;
  level: "info" | "debug" | "error";
  text: string;
  timestampMs: number;
}

export interface HostRunState {
  host: string;
  state: string;
  detail?: string | null;
}

export interface AutomationStateEvent {
  runId: string;
  status: string;
  hosts: HostRunState[];
}

export interface AutomationTasksChangedEvent {
  taskCode: string;
  md5: string;
  version: string;
  name: string;
}

export interface AutomationDoneEvent {
  runId: string;
  status: string;
  historyId: string;
  result: RunSummary;
}

export interface HostAuditRecord {
  id: number;
  historyId: string;
  hostIp: string;
  hostCode: string;
  taskName: string;
  stepIndex: number;
  stepLabel: string;
  status: string;
  reason: string;
  stdoutTail: string;
  error: string;
  timestampMs: number;
  logFile: string;
}

export interface AnnouncementItem {
  id: number;
  title: string;
  content: string;
  published_at?: string;
  created_at?: string;
  updated_at?: string;
}

// ---------------------------------------------------------------------------
// Visual builder drafts

export type StepActionKind =
  | "if"
  | "run"
  | "upload"
  | "download"
  | "wait_for"
  | "kill_process"
  | "template"
  | "lineinfile"
  | "set_fact"
  | "assert"
  | "flush_handlers"
  | "join";

export interface FactRowDraft {
  key: string;
  type: "string" | "number" | "boolean";
  value: string;
}

export interface StepDraft {
  uid: string;
  name: string;
  action: StepActionKind;
  ifExpr: string;
  thenSteps: StepDraft[];
  elseSteps: StepDraft[];
  run: string;
  uploadSrc: string;
  uploadDst: string;
  downloadSrc: string;
  downloadDst: string;
  waitMode: "file" | "process" | "command" | "job";
  waitFile: string;
  waitProcess: string;
  waitCommand: string;
  waitJob: string;
  waitContains: string;
  waitContainsAny: string;
  waitRegex: string;
  waitExpectRc: string;
  waitState: "" | "present" | "absent";
  waitTimeout: string;
  waitInterval: string;
  killPattern: string;
  killSignal: string;
  templateSrc: string;
  templateContent: string;
  templateDst: string;
  templateOwner: string;
  templateGroup: string;
  templateMode: string;
  templateBackup: boolean;
  templateValidate: string;
  linePath: string;
  lineLine: string;
  lineRegexp: string;
  lineState: "present" | "absent";
  lineInsertAfter: string;
  lineCreate: boolean;
  lineBackup: boolean;
  lineOwner: string;
  lineGroup: string;
  lineMode: string;
  factRows: FactRowDraft[];
  assertThat: string;
  assertFailMsg: string;
  background: boolean;
  job: string;
  async: boolean;
  join: boolean;
  raw: boolean;
  register: string;
  cwd: string;
  become: boolean;
  creates: string;
  removes: string;
  ignoreErrors: boolean;
  retries: string;
  retryDelay: string;
  timeout: string;
  until: string;
  changedWhen: string;
  failedWhen: string;
  loopMode: "none" | "expr" | "list";
  loopExpr: string;
  loopList: string;
  loopVar: string;
  notify: string;
  flushHandlers: boolean;
}

export interface TaskDraft {
  uid: string;
  name: string;
  tags: string;
  mode: "steps" | "condition" | "run";
  condition: string;
  steps: StepDraft[];
  thenSteps: StepDraft[];
  elseSteps: StepDraft[];
  onFailure: StepDraft[];
  run: string;
  raw: boolean;
  become: boolean;
  serial: string;
  notify: string;
}

export interface HandlerDraft {
  uid: string;
  name: string;
  run: string;
  raw: boolean;
  steps: StepDraft[];
}

export interface VarRowDraft {
  key: string;
  type: "string" | "number" | "boolean";
  value: string;
}

export interface TaskDocumentDraft {
  delims: "" | "dollar" | "go";
  vars: VarRowDraft[];
  handlers: HandlerDraft[];
  tasks: TaskDraft[];
}

export interface TaskPackageDraft {
  info: PackageInfo;
  commands: TaskCommand[];
  documents: Record<string, TaskDocumentDraft>;
  extraFiles: Record<string, string>;
  infoText: string;
  version: string;
  baseTaskCode?: string;
  baseMd5?: string;
}
