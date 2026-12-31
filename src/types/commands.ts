import type {
  AiAttachment,
  AiAuditRecord,
  AiChatRequest,
  AiChatStart,
  AiCompactResult,
  AiConfig,
  AiConfigView,
  AiInventory,
  AiOllamaModel,
  AiMcpHttpStatus,
  AiConversationDetail,
  AiConversationSummary,
  AiDeltaEvent,
  AiDiagnosticRecord,
  AiDoneEvent,
  AiProviderConfig,
  AiReasoningEvent,
  AiReportDetail,
  AiReportSummary,
  AiToolCallEvent,
  AiToolResultEvent,
} from "./ai";
import type {
  AutomationDoneEvent,
  AutomationLogEvent,
  AutomationProject,
  AutomationProjectInput,
  AutomationStateEvent,
  AutomationTasksChangedEvent,
  HistoryPage,
  HistoryRecord,
  HostAuditRecord,
  PackageSource,
  RunInfo,
  RunTaskInput,
  TaskList,
  TaskSaved,
} from "./automation";
import type {
  AddressScanInput,
  AlertEvent,
  BaudScanInput,
  CustomWriteInput,
  DebugData,
  DebugState,
  Definition,
  DefinitionInput,
  DefinitionSnapshot,
  Frame,
  NetworkData,
  NetworkScanInput,
  NetworkStartInput,
  NetworkState,
  NewSessionInput,
  RawSendInput,
  ScanDone,
  ScanProgress,
  ScanResult,
  SerialPortInfo,
  Session,
  SessionStatusEvent,
  SlaveIdScanInput,
  SlaveValueInput,
  UpdateSessionInput,
  WorkspaceSnapshot,
} from "./models";
import type {
  DbCompareInput,
  DbConnectInput,
  DbConnectionState,
  DbCreateDatabaseInput,
  DbDataCompareInput,
  DbDataCompareResult,
  DbDatabase,
  DbDeleteRowInput,
  DbExportInput,
  DbExportResult,
  DbImportInput,
  DbImportResult,
  DbInsertRowInput,
  DbInsertRowResult,
  DbQueryInput,
  DbQueryResult,
  DbStructureCompareResult,
  DbTable,
  DbTableDataInput,
  DbTableMeta,
  DbUpdateRowInput,
  DbUpdateRowResult,
} from "./database";
import type {
  ArpCapabilities,
  ArpScanInput,
  ArpScanResult,
  ContinuousPingInput,
  DnsQueryInput,
  DnsResult,
  FileServerStartInput,
  FileServerStatus,
  HttpRequestInput,
  HashInput,
  HttpResponse,
  MqttBrokerInput,
  MqttMessage,
  MqttPublishInput,
  MqttState,
  MqttSubscribeInput,
  DiscoveryInput,
  DiscoveryResult,
  FsListInput,
  FsListResult,
  PingInput,
  PortListInput,
  PortListResult,
  PublicIpInfo,
  RenameInput,
  RenameResult,
  SearchInput,
  SnmpInput,
  SnmpResult,
  McpToolDescriptor,
  SpeedTestInput,
  SpeedTestResult,
  SshConnectInput,
  SshDownloadInput,
  SshFileContent,
  SshInput,
  SshListResult,
  SshReadResult,
  SshResult,
  SshCwdEvent,
  SshDataEvent,
  SshSessionState,
  SshTransferEvent,
  SshTransferInput,
  SshWriteFileInput,
  SshWriteFileResult,
  LocalFileContent,
  LocalFileWriteResult,
  SslCertInput,
  SslCertResult,
  TelnetResult,
  TextConvertInput,
  TextConvertResult,
  TelnetTestInput,
  ToolEvent,
  ToolFileFilter,
  TracerouteInput,
  MdPdfInput,
  MdPdfResult,
  ScreenshotCapture,
  DiffCompareInput,
  DiffCompareResult,
  DiffPatchCreateInput,
  DiffPatchCreateResult,
  DiffPatchApplyInput,
  DiffPatchApplyResult,
} from "./tools";

export type AppEventName =
  | "session:data"
  | "session:frames"
  | "session:status"
  | "debug:data"
  | "debug:state"
  | "alert:event"
  | "network:state"
  | "network:data"
  | "workspace:updated"
  | "scan:progress"
  | "scan:result"
  | "scan:done"
  | "tool:event"
  | "mqtt:state"
  | "mqtt:message"
  | "ssh:state"
  | "ssh:data"
  | "ssh:cwd"
  | "ssh:transfer"
  | "automation:log"
  | "automation:state"
  | "automation:done"
  | "automation:tasks_changed"
  | "ai:delta"
  | "ai:reasoning"
  | "ai:tool_call"
  | "ai:tool_result"
  | "ai:done";

export interface AppEventMap {
  "session:data": DefinitionSnapshot;
  "session:frames": { sessionId: string; frames: Frame[] };
  "session:status": SessionStatusEvent;
  "debug:data": DebugData;
  "debug:state": DebugState;
  "alert:event": AlertEvent;
  "network:state": NetworkState;
  "network:data": NetworkData;
  "workspace:updated": WorkspaceSnapshot;
  "scan:progress": ScanProgress;
  "scan:result": ScanResult;
  "scan:done": ScanDone;
  "tool:event": ToolEvent;
  "mqtt:state": MqttState;
  "mqtt:message": MqttMessage;
  "ssh:state": SshSessionState;
  "ssh:data": SshDataEvent;
  "ssh:cwd": SshCwdEvent;
  "ssh:transfer": SshTransferEvent;
  "automation:log": AutomationLogEvent;
  "automation:state": AutomationStateEvent;
  "automation:done": AutomationDoneEvent;
  "automation:tasks_changed": AutomationTasksChangedEvent;
  "ai:delta": AiDeltaEvent;
  "ai:reasoning": AiReasoningEvent;
  "ai:tool_call": AiToolCallEvent;
  "ai:tool_result": AiToolResultEvent;
  "ai:done": AiDoneEvent;
}

export interface IpcApi {
  readonly mode: "tauri" | "demo";
  boot(): Promise<WorkspaceSnapshot>;
  listSerialPorts(): Promise<SerialPortInfo[]>;
  createSession(input: NewSessionInput): Promise<Session>;
  deleteSession(sessionId: string): Promise<void>;
  connectSession(sessionId: string): Promise<void>;
  disconnectSession(sessionId: string): Promise<void>;
  updateSession(sessionId: string, input: UpdateSessionInput): Promise<void>;
  writeSlaveValue(sessionId: string, input: SlaveValueInput): Promise<number>;
  saveTextFile(
    suggestedName: string,
    contents: string,
    format?: "csv" | "json" | "md" | "txt",
  ): Promise<boolean>;
  openTextFile(): Promise<string | null>;
  setPolling(sessionId: string, enabled: boolean): Promise<void>;
  readOnce(sessionId: string, definitionId: string): Promise<void>;
  setDefinitionEnabled(sessionId: string, definitionId: string, enabled: boolean): Promise<void>;
  createDefinition(sessionId: string, input: DefinitionInput): Promise<Definition>;
  updateDefinition(
    sessionId: string,
    definitionId: string,
    input: DefinitionInput,
  ): Promise<Definition>;
  deleteDefinition(sessionId: string, definitionId: string): Promise<void>;
  scanSlaveIds(input: SlaveIdScanInput): Promise<string>;
  scanAddresses(input: AddressScanInput): Promise<string>;
  scanBaudRates(input: BaudScanInput): Promise<string>;
  scanNetwork(input: NetworkScanInput): Promise<string>;
  cancelScan(scanId: string): Promise<void>;
  writeRegister(
    sessionId: string,
    definitionId: string,
    address: number,
    value: string,
  ): Promise<void>;
  writeCustom(
    sessionId: string,
    definitionId: string | null,
    input: CustomWriteInput,
  ): Promise<void>;
  startDebug(sessionId: string): Promise<void>;
  stopDebug(sessionId: string): Promise<void>;
  sendDebug(sessionId: string, input: RawSendInput): Promise<number>;
  startNetwork(sessionId: string, input: NetworkStartInput): Promise<NetworkState>;
  stopNetwork(sessionId: string): Promise<void>;
  sendNetwork(sessionId: string, input: RawSendInput): Promise<number>;
  toolDnsQuery(input: DnsQueryInput): Promise<DnsResult>;
  toolTelnetTest(input: TelnetTestInput): Promise<TelnetResult>;
  toolHttpRequest(input: HttpRequestInput): Promise<HttpResponse>;
  pickFile(filters?: ToolFileFilter[]): Promise<string | null>;
  pickDirectory(): Promise<string | null>;
  readTextFile(path: string): Promise<string>;
  readFileBase64(path: string): Promise<LocalFileContent>;
  writeFileBase64(path: string, data: string): Promise<LocalFileWriteResult>;
  saveBase64File(path: string, data: string): Promise<void>;
  toolPingStart(input: PingInput): Promise<string>;
  toolLatencyStart(input: ContinuousPingInput): Promise<string>;
  toolTracerouteStart(input: TracerouteInput): Promise<string>;
  toolTaskCancel(taskId: string): Promise<boolean>;
  toolArpCapabilities(): Promise<ArpCapabilities>;
  toolArpScan(input: ArpScanInput): Promise<ArpScanResult>;
  toolHashStart(input: HashInput): Promise<string>;
  toolSearchStart(input: SearchInput): Promise<string>;
  toolFileserverStart(input: FileServerStartInput): Promise<FileServerStatus>;
  toolFileserverStop(): Promise<FileServerStatus>;
  toolFileserverStatus(path?: string): Promise<FileServerStatus>;
  toolMqttStart(input: MqttBrokerInput): Promise<void>;
  toolMqttStop(brokerId: string): Promise<boolean>;
  toolMqttPublish(input: MqttPublishInput): Promise<void>;
  toolMqttSubscribe(input: MqttSubscribeInput): Promise<void>;
  toolMqttUnsubscribe(brokerId: string, topic: string): Promise<void>;
  toolPublicIp(): Promise<PublicIpInfo>;
  toolSshConnect(input: SshConnectInput): Promise<SshSessionState>;
  toolSshList(): Promise<SshSessionState[]>;
  toolSshWrite(sessionId: string, data: string): Promise<void>;
  toolSshResize(sessionId: string, cols: number, rows: number): Promise<void>;
  toolSshDisconnect(sessionId: string): Promise<boolean>;
  toolSshSftpList(sessionId: string, path?: string): Promise<SshListResult>;
  toolSshSftpMkdir(sessionId: string, path: string): Promise<void>;
  toolSshSftpRemove(sessionId: string, path: string, isDir: boolean): Promise<void>;
  toolSshSftpRename(sessionId: string, from: string, to: string): Promise<void>;
  toolSshSftpReadFile(sessionId: string, path: string): Promise<SshFileContent>;
  toolSshSftpWriteFile(input: SshWriteFileInput): Promise<SshWriteFileResult>;
  toolSshUpload(input: SshTransferInput): Promise<void>;
  toolSshDownload(input: SshDownloadInput): Promise<void>;
  toolSshSetCwdTracking(sessionId: string, enabled: boolean): Promise<void>;
  toolSshReadOutput(sessionId: string, cursor?: number): Promise<SshReadResult>;
  toolSshMcpTools(): Promise<McpToolDescriptor[]>;
  toolSshMcpCall(name: string, args: Record<string, unknown>): Promise<unknown>;
  toolDbConnect(input: DbConnectInput): Promise<DbConnectionState>;
  toolDbList(): Promise<DbConnectionState[]>;
  toolDbDisconnect(sessionId: string): Promise<boolean>;
  toolDbDatabases(sessionId: string): Promise<DbDatabase[]>;
  toolDbTables(sessionId: string, database?: string): Promise<DbTable[]>;
  toolDbQuery(input: DbQueryInput): Promise<DbQueryResult>;
  toolDbTableData(input: DbTableDataInput): Promise<DbQueryResult>;
  toolDbTableMeta(
    sessionId: string,
    database: string | undefined,
    table: string,
  ): Promise<DbTableMeta>;
  toolDbUpdateRow(input: DbUpdateRowInput): Promise<DbUpdateRowResult>;
  toolDbInsertRow(input: DbInsertRowInput): Promise<DbInsertRowResult>;
  toolDbDeleteRow(input: DbDeleteRowInput): Promise<DbUpdateRowResult>;
  toolDbCreateDatabase(input: DbCreateDatabaseInput): Promise<void>;
  toolDbCompareStructure(input: DbCompareInput): Promise<DbStructureCompareResult>;
  toolDbCompareData(input: DbDataCompareInput): Promise<DbDataCompareResult>;
  toolDbExportSql(input: DbExportInput): Promise<DbExportResult>;
  toolDbImportSql(input: DbImportInput): Promise<DbImportResult>;
  secretSave(key: string, value: string): Promise<void>;
  secretLoad(key: string): Promise<string | null>;
  secretDelete(key: string): Promise<void>;
  toolMdPdfPreview(input: MdPdfInput): Promise<string>;
  toolMdPdf(input: MdPdfInput, path: string): Promise<MdPdfResult>;
  toolScreenshotCapture(): Promise<ScreenshotCapture>;
  toolScreenshotCopy(dataUrl: string): Promise<void>;
  toolDiffCompare(input: DiffCompareInput): Promise<DiffCompareResult>;
  toolDiffCreatePatch(input: DiffPatchCreateInput): Promise<DiffPatchCreateResult>;
  toolDiffApplyPatch(input: DiffPatchApplyInput): Promise<DiffPatchApplyResult>;
  pickSavePath(suggestedName: string): Promise<string | null>;
  toolSshExecute(input: SshInput): Promise<SshResult>;
  toolLanDiscovery(input: DiscoveryInput): Promise<DiscoveryResult>;
  toolSpeedtestRun(input: SpeedTestInput): Promise<SpeedTestResult>;
  toolSslCert(input: SslCertInput): Promise<SslCertResult>;
  toolSnmpQuery(input: SnmpInput): Promise<SnmpResult>;
  toolTextConvert(input: TextConvertInput): Promise<TextConvertResult>;
  toolFsList(input: FsListInput): Promise<FsListResult>;
  toolFsRename(input: RenameInput): Promise<RenameResult>;
  toolPortList(input: PortListInput): Promise<PortListResult>;
  automationTasksList(serverUrl: string): Promise<TaskList>;
  automationTaskDownload(
    serverUrl: string,
    taskCode: string,
    md5?: string | null,
  ): Promise<TaskSaved>;
  automationTaskDeleteLocal(taskCode: string, md5: string): Promise<void>;
  automationTaskImportZip(zipPath: string): Promise<TaskSaved>;
  automationTaskExportZip(taskCode: string, md5: string, zipPath: string): Promise<void>;
  automationTaskValidate(yaml: string): Promise<void>;
  automationTaskLoadSource(taskCode: string, md5: string): Promise<PackageSource>;
  automationTaskSave(source: PackageSource): Promise<TaskSaved>;
  automationAnnouncements(serverUrl: string): Promise<unknown>;
  automationProjectsList(): Promise<AutomationProject[]>;
  automationProjectCreate(input: AutomationProjectInput): Promise<AutomationProject>;
  automationProjectUpdate(id: string, input: AutomationProjectInput): Promise<AutomationProject>;
  automationProjectDelete(id: string): Promise<void>;
  automationHistoryList(
    projectId?: string | null,
    taskCode?: string | null,
    page?: number,
    size?: number,
  ): Promise<HistoryPage>;
  automationHistoryDetail(historyId: string): Promise<HistoryRecord>;
  automationHistoryDelete(historyId: string): Promise<void>;
  automationHistoryHostLogs(historyId: string): Promise<Record<string, string>>;
  automationHistoryExportPackage(historyId: string, zipPath: string): Promise<void>;
  automationHostAudit(
    historyId?: string | null,
    hostIp?: string | null,
    limit?: number,
  ): Promise<HostAuditRecord[]>;
  automationHistoryRetryUpload(historyId: string, serverUrl: string): Promise<void>;
  automationRun(input: RunTaskInput): Promise<RunInfo>;
  automationStop(runId: string): Promise<void>;
  automationRunsList(): Promise<RunInfo[]>;
  aiConfigGet(): Promise<AiConfigView>;
  aiConfigSave(config: AiConfig): Promise<AiConfigView>;
  aiInventorySync(inventory: AiInventory): Promise<void>;
  aiOllamaModels(baseUrl?: string | null): Promise<AiOllamaModel[]>;
  aiOllamaPullModel(model: string, baseUrl?: string | null): Promise<string>;
  aiMcpHttpStatus(): Promise<AiMcpHttpStatus>;
  aiTestConnection(provider?: AiProviderConfig | null, profileId?: string | null): Promise<string>;
  aiChatSend(request: AiChatRequest): Promise<AiChatStart>;
  aiChatSteer(runId: string, message: string, attachments?: AiAttachment[]): Promise<void>;
  aiChatStop(runId: string): Promise<boolean>;
  aiApprovalRespond(runId: string, callId: string, approved: boolean): Promise<boolean>;
  aiConversationsList(): Promise<AiConversationSummary[]>;
  aiConversationGet(id: string): Promise<AiConversationDetail>;
  aiConversationDelete(id: string): Promise<void>;
  aiConversationCompact(id: string): Promise<AiCompactResult>;
  aiAuditList(limit?: number): Promise<AiAuditRecord[]>;
  aiReportsList(query?: string): Promise<AiReportSummary[]>;
  aiReportGet(id: string): Promise<AiReportDetail>;
  aiReportDelete(id: string): Promise<void>;
  aiDiagnosticsList(limit?: number): Promise<AiDiagnosticRecord[]>;
  aiDiagnosticsClear(): Promise<void>;
  on<K extends AppEventName>(
    event: K,
    handler: (payload: AppEventMap[K]) => void,
  ): Promise<() => void>;
}
