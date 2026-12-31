import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type { AppEventMap, AppEventName, IpcApi } from "@/types/commands";
import type {
  AddressScanInput,
  BaudScanInput,
  CustomWriteInput,
  Definition,
  DefinitionInput,
  NetworkScanInput,
  NetworkStartInput,
  NetworkState,
  NewSessionInput,
  RawSendInput,
  SerialPortInfo,
  Session,
  SlaveIdScanInput,
  SlaveValueInput,
  UpdateSessionInput,
  WorkspaceSnapshot,
} from "@/types/models";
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
} from "@/types/database";
import type {
  ArpCapabilities,
  ArpScanInput,
  ArpScanResult,
  ContinuousPingInput,
  DiscoveryInput,
  DiscoveryResult,
  DnsQueryInput,
  DnsResult,
  FileServerStartInput,
  FsListInput,
  FsListResult,
  FileServerStatus,
  HttpRequestInput,
  HashInput,
  HttpResponse,
  MqttBrokerInput,
  MqttPublishInput,
  MqttSubscribeInput,
  PingInput,
  PortListInput,
  PortListResult,
  PublicIpInfo,
  RenameInput,
  RenameResult,
  SearchInput,
  McpToolDescriptor,
  SnmpInput,
  SnmpResult,
  SpeedTestInput,
  SpeedTestResult,
  SshConnectInput,
  SshDownloadInput,
  SshFileContent,
  SshInput,
  SshListResult,
  SshReadResult,
  SshResult,
  SshSessionState,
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
} from "@/types/tools";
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
  AiDiagnosticRecord,
  AiProviderConfig,
  AiReportDetail,
  AiReportSummary,
} from "@/types/ai";
import type {
  AutomationProject,
  AutomationProjectInput,
  HistoryPage,
  HistoryRecord,
  HostAuditRecord,
  PackageSource,
  RunInfo,
  RunTaskInput,
  TaskList,
  TaskSaved,
} from "@/types/automation";
import { createDemoBridge } from "./demo-bridge";

function createTauriBridge(): IpcApi {
  return {
    mode: "tauri",
    boot: () => invoke<WorkspaceSnapshot>("workspace_get"),
    listSerialPorts: () => invoke<SerialPortInfo[]>("list_serial_ports"),
    createSession: (input: NewSessionInput) => invoke<Session>("session_create", { input }),
    deleteSession: (sessionId: string) => invoke<void>("session_delete", { sessionId }),
    connectSession: (sessionId: string) => invoke<void>("session_connect", { sessionId }),
    disconnectSession: (sessionId: string) => invoke<void>("session_disconnect", { sessionId }),
    updateSession: (sessionId: string, input: UpdateSessionInput) =>
      invoke<void>("session_update", { sessionId, input }),
    writeSlaveValue: (sessionId: string, input: SlaveValueInput) =>
      invoke<number>("slave_write_value", { sessionId, input }),
    saveTextFile: async (
      suggestedName: string,
      contents: string,
      format: "csv" | "json" | "md" | "txt" = "csv",
    ) => {
      const filters =
        format === "json"
          ? [{ name: "JSON", extensions: ["json"] }]
          : format === "md"
            ? [{ name: "Markdown", extensions: ["md"] }]
            : format === "txt"
              ? [{ name: "Text", extensions: ["txt"] }]
              : [{ name: "CSV", extensions: ["csv"] }];
      const path = await save({
        defaultPath: suggestedName,
        filters,
      });
      if (!path) return false;
      await invoke<void>("save_text_file", { path, contents });
      return true;
    },
    openTextFile: async () => {
      const path = await open({
        multiple: false,
        directory: false,
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (!path || Array.isArray(path)) return null;
      return invoke<string>("read_text_file", { path });
    },
    setPolling: (sessionId: string, enabled: boolean) =>
      invoke<void>("session_set_polling", { sessionId, enabled }),
    readOnce: (sessionId: string, definitionId: string) =>
      invoke<void>("definition_read_once", { sessionId, definitionId }),
    setDefinitionEnabled: (sessionId: string, definitionId: string, enabled: boolean) =>
      invoke<void>("definition_set_enabled", { sessionId, definitionId, enabled }),
    createDefinition: (sessionId: string, input: DefinitionInput) =>
      invoke<Definition>("definition_create", { sessionId, input }),
    updateDefinition: (sessionId: string, definitionId: string, input: DefinitionInput) =>
      invoke<Definition>("definition_update", { sessionId, definitionId, input }),
    deleteDefinition: (sessionId: string, definitionId: string) =>
      invoke<void>("definition_delete", { sessionId, definitionId }),
    scanSlaveIds: (input: SlaveIdScanInput) => invoke<string>("scan_slave_ids", { input }),
    scanAddresses: (input: AddressScanInput) => invoke<string>("scan_addresses", { input }),
    scanBaudRates: (input: BaudScanInput) => invoke<string>("scan_baud_rates", { input }),
    scanNetwork: (input: NetworkScanInput) => invoke<string>("scan_network", { input }),
    cancelScan: (scanId: string) => invoke<void>("scan_cancel", { scanId }),
    writeRegister: (sessionId: string, definitionId: string, address: number, value: string) =>
      invoke<void>("write_register", { sessionId, definitionId, address, value }),
    writeCustom: (sessionId: string, definitionId: string | null, input: CustomWriteInput) =>
      invoke<void>("write_custom", { sessionId, definitionId, input }),
    startDebug: (sessionId: string) => invoke<void>("debug_start", { sessionId }),
    stopDebug: (sessionId: string) => invoke<void>("debug_stop", { sessionId }),
    sendDebug: (sessionId: string, input: RawSendInput) =>
      invoke<number>("debug_send", { sessionId, input }),
    startNetwork: (sessionId: string, input: NetworkStartInput) =>
      invoke<NetworkState>("network_start", { sessionId, input }),
    stopNetwork: (sessionId: string) => invoke<void>("network_stop", { sessionId }),
    sendNetwork: (sessionId: string, input: RawSendInput) =>
      invoke<number>("network_send", { sessionId, input }),
    toolDnsQuery: (input: DnsQueryInput) => invoke<DnsResult>("tool_dns_query", { input }),
    toolTelnetTest: (input: TelnetTestInput) => invoke<TelnetResult>("tool_telnet_test", { input }),
    toolHttpRequest: (input: HttpRequestInput) =>
      invoke<HttpResponse>("tool_http_request", { input }),
    pickFile: async (filters: ToolFileFilter[] = []) => {
      const path = await open({
        multiple: false,
        directory: false,
        filters: filters.length ? filters : undefined,
      });
      return typeof path === "string" ? path : null;
    },
    pickDirectory: async () => {
      const path = await open({ multiple: false, directory: true });
      return typeof path === "string" ? path : null;
    },
    readTextFile: (path: string) => invoke<string>("read_text_file", { path }),
    readFileBase64: (path: string) => invoke<LocalFileContent>("read_file_base64", { path }),
    writeFileBase64: (path: string, data: string) =>
      invoke<LocalFileWriteResult>("write_file_base64", { path, data }),
    saveBase64File: (path: string, data: string) =>
      invoke<void>("save_base64_file", { path, data }),
    toolPingStart: (input: PingInput) => invoke<string>("tool_ping_start", { input }),
    toolLatencyStart: (input: ContinuousPingInput) =>
      invoke<string>("tool_latency_start", { input }),
    toolTracerouteStart: (input: TracerouteInput) =>
      invoke<string>("tool_traceroute_start", { input }),
    toolTaskCancel: (taskId: string) => invoke<boolean>("tool_task_cancel", { taskId }),
    toolArpCapabilities: () => invoke<ArpCapabilities>("tool_arp_capabilities"),
    toolArpScan: (input: ArpScanInput) => invoke<ArpScanResult>("tool_arp_scan", { input }),
    toolHashStart: (input: HashInput) => invoke<string>("tool_hash_start", { input }),
    toolSearchStart: (input: SearchInput) => invoke<string>("tool_search_start", { input }),
    toolFileserverStart: (input: FileServerStartInput) =>
      invoke<FileServerStatus>("tool_fileserver_start", { input }),
    toolFileserverStop: () => invoke<FileServerStatus>("tool_fileserver_stop"),
    toolFileserverStatus: (path?: string) =>
      invoke<FileServerStatus>("tool_fileserver_status", { path: path || null }),
    toolMqttStart: (input: MqttBrokerInput) => invoke<void>("tool_mqtt_start", { input }),
    toolMqttStop: (brokerId: string) => invoke<boolean>("tool_mqtt_stop", { brokerId }),
    toolMqttPublish: (input: MqttPublishInput) => invoke<void>("tool_mqtt_publish", { input }),
    toolMqttSubscribe: (input: MqttSubscribeInput) =>
      invoke<void>("tool_mqtt_subscribe", { input }),
    toolMqttUnsubscribe: (brokerId: string, topic: string) =>
      invoke<void>("tool_mqtt_unsubscribe", { brokerId, topic }),
    toolPublicIp: () => invoke<PublicIpInfo>("tool_public_ip"),
    toolSshConnect: (input: SshConnectInput) =>
      invoke<SshSessionState>("tool_ssh_connect", { input }),
    toolSshList: () => invoke<SshSessionState[]>("tool_ssh_list"),
    toolSshWrite: (sessionId: string, data: string) =>
      invoke<void>("tool_ssh_write", { sessionId, data }),
    toolSshResize: (sessionId: string, cols: number, rows: number) =>
      invoke<void>("tool_ssh_resize", { sessionId, cols, rows }),
    toolSshDisconnect: (sessionId: string) => invoke<boolean>("tool_ssh_disconnect", { sessionId }),
    toolSshSftpList: (sessionId: string, path?: string) =>
      invoke<SshListResult>("tool_ssh_sftp_list", { sessionId, path: path || null }),
    toolSshSftpMkdir: (sessionId: string, path: string) =>
      invoke<void>("tool_ssh_sftp_mkdir", { sessionId, path }),
    toolSshSftpRemove: (sessionId: string, path: string, isDir: boolean) =>
      invoke<void>("tool_ssh_sftp_remove", { sessionId, path, isDir }),
    toolSshSftpRename: (sessionId: string, from: string, to: string) =>
      invoke<void>("tool_ssh_sftp_rename", { sessionId, from, to }),
    toolSshSftpReadFile: (sessionId: string, path: string) =>
      invoke<SshFileContent>("tool_ssh_sftp_read_file", { sessionId, path }),
    toolSshSftpWriteFile: (input: SshWriteFileInput) =>
      invoke<SshWriteFileResult>("tool_ssh_sftp_write_file", { input }),
    toolSshUpload: (input: SshTransferInput) => invoke<void>("tool_ssh_upload", { input }),
    toolSshDownload: (input: SshDownloadInput) => invoke<void>("tool_ssh_download", { input }),
    toolSshSetCwdTracking: (sessionId: string, enabled: boolean) =>
      invoke<void>("tool_ssh_set_cwd_tracking", { sessionId, enabled }),
    toolSshReadOutput: (sessionId: string, cursor?: number) =>
      invoke<SshReadResult>("tool_ssh_read_output", { sessionId, cursor: cursor ?? null }),
    toolSshMcpTools: () => invoke<McpToolDescriptor[]>("tool_ssh_mcp_tools"),
    toolSshMcpCall: (name: string, args: Record<string, unknown>) =>
      invoke<unknown>("tool_ssh_mcp_call", { request: { name, arguments: args } }),
    toolDbConnect: (input: DbConnectInput) =>
      invoke<DbConnectionState>("tool_db_connect", { input }),
    toolDbList: () => invoke<DbConnectionState[]>("tool_db_list"),
    toolDbDisconnect: (sessionId: string) => invoke<boolean>("tool_db_disconnect", { sessionId }),
    toolDbDatabases: (sessionId: string) =>
      invoke<DbDatabase[]>("tool_db_databases", { sessionId }),
    toolDbTables: (sessionId: string, database?: string) =>
      invoke<DbTable[]>("tool_db_tables", { sessionId, database: database || null }),
    toolDbQuery: (input: DbQueryInput) => invoke<DbQueryResult>("tool_db_query", { input }),
    toolDbTableData: (input: DbTableDataInput) =>
      invoke<DbQueryResult>("tool_db_table_data", { input }),
    toolDbTableMeta: (sessionId: string, database: string | undefined, table: string) =>
      invoke<DbTableMeta>("tool_db_table_meta", { sessionId, database: database || null, table }),
    toolDbUpdateRow: (input: DbUpdateRowInput) =>
      invoke<DbUpdateRowResult>("tool_db_update_row", { input }),
    toolDbInsertRow: (input: DbInsertRowInput) =>
      invoke<DbInsertRowResult>("tool_db_insert_row", { input }),
    toolDbDeleteRow: (input: DbDeleteRowInput) =>
      invoke<DbUpdateRowResult>("tool_db_delete_row", { input }),
    toolDbCreateDatabase: (input: DbCreateDatabaseInput) =>
      invoke<void>("tool_db_create_database", { input }),
    toolDbCompareStructure: (input: DbCompareInput) =>
      invoke<DbStructureCompareResult>("tool_db_compare_structure", { input }),
    toolDbCompareData: (input: DbDataCompareInput) =>
      invoke<DbDataCompareResult>("tool_db_compare_data", { input }),
    toolDbExportSql: (input: DbExportInput) =>
      invoke<DbExportResult>("tool_db_export_sql", { input }),
    toolDbImportSql: (input: DbImportInput) =>
      invoke<DbImportResult>("tool_db_import_sql", { input }),
    secretSave: (key: string, value: string) => invoke<void>("secret_save", { key, value }),
    secretLoad: (key: string) => invoke<string | null>("secret_load", { key }),
    secretDelete: (key: string) => invoke<void>("secret_delete", { key }),
    toolMdPdfPreview: (input: MdPdfInput) => invoke<string>("tool_md_pdf_preview", { input }),
    toolMdPdf: (input: MdPdfInput, path: string) =>
      invoke<MdPdfResult>("tool_md_pdf", { input, path }),
    toolScreenshotCapture: () => invoke<ScreenshotCapture>("tool_screenshot_capture"),
    toolScreenshotCopy: (dataUrl: string) => invoke<void>("tool_screenshot_copy", { dataUrl }),
    toolDiffCompare: (input: DiffCompareInput) =>
      invoke<DiffCompareResult>("tool_diff_compare", { input }),
    toolDiffCreatePatch: (input: DiffPatchCreateInput) =>
      invoke<DiffPatchCreateResult>("tool_diff_create_patch", { input }),
    toolDiffApplyPatch: (input: DiffPatchApplyInput) =>
      invoke<DiffPatchApplyResult>("tool_diff_apply_patch", { input }),
    pickSavePath: async (suggestedName: string) => {
      const path = await save({ defaultPath: suggestedName });
      return typeof path === "string" ? path : null;
    },
    toolSshExecute: (input: SshInput) => invoke<SshResult>("tool_ssh_execute", { input }),
    toolLanDiscovery: (input: DiscoveryInput) =>
      invoke<DiscoveryResult>("tool_lan_discovery", { input }),
    toolSpeedtestRun: (input: SpeedTestInput) =>
      invoke<SpeedTestResult>("tool_speedtest_run", { input }),
    toolSslCert: (input: SslCertInput) => invoke<SslCertResult>("tool_ssl_cert", { input }),
    toolSnmpQuery: (input: SnmpInput) => invoke<SnmpResult>("tool_snmp_query", { input }),
    toolTextConvert: (input: TextConvertInput) =>
      invoke<TextConvertResult>("tool_text_convert", { input }),
    toolFsList: (input: FsListInput) => invoke<FsListResult>("tool_fs_list", { input }),
    toolFsRename: (input: RenameInput) => invoke<RenameResult>("tool_fs_rename", { input }),
    toolPortList: (input: PortListInput) => invoke<PortListResult>("tool_port_list", { input }),
    automationTasksList: (serverUrl: string) =>
      invoke<TaskList>("automation_tasks_list", { serverUrl }),
    automationTaskDownload: (serverUrl: string, taskCode: string, md5?: string | null) =>
      invoke<TaskSaved>("automation_task_download", {
        serverUrl,
        taskCode,
        md5: md5 ?? null,
      }),
    automationTaskDeleteLocal: (taskCode: string, md5: string) =>
      invoke<void>("automation_task_delete_local", { taskCode, md5 }),
    automationTaskImportZip: (zipPath: string) =>
      invoke<TaskSaved>("automation_task_import_zip", { zipPath }),
    automationTaskExportZip: (taskCode: string, md5: string, zipPath: string) =>
      invoke<void>("automation_task_export_zip", { taskCode, md5, zipPath }),
    automationTaskValidate: (yaml: string) => invoke<void>("automation_task_validate", { yaml }),
    automationTaskLoadSource: (taskCode: string, md5: string) =>
      invoke<PackageSource>("automation_task_load_source", { taskCode, md5 }),
    automationTaskSave: (source: PackageSource) =>
      invoke<TaskSaved>("automation_task_save", { source }),
    automationAnnouncements: (serverUrl: string) =>
      invoke<unknown>("automation_announcements", { serverUrl }),
    automationProjectsList: () => invoke<AutomationProject[]>("automation_projects_list"),
    automationProjectCreate: (input: AutomationProjectInput) =>
      invoke<AutomationProject>("automation_project_create", { input }),
    automationProjectUpdate: (id: string, input: AutomationProjectInput) =>
      invoke<AutomationProject>("automation_project_update", { id, input }),
    automationProjectDelete: (id: string) => invoke<void>("automation_project_delete", { id }),
    automationHistoryList: (
      projectId?: string | null,
      taskCode?: string | null,
      page = 1,
      size = 20,
    ) =>
      invoke<HistoryPage>("automation_history_list", {
        projectId: projectId || null,
        taskCode: taskCode || null,
        page,
        size,
      }),
    automationHistoryDetail: (historyId: string) =>
      invoke<HistoryRecord>("automation_history_detail", { historyId }),
    automationHistoryDelete: (historyId: string) =>
      invoke<void>("automation_history_delete", { historyId }),
    automationHistoryHostLogs: (historyId: string) =>
      invoke<Record<string, string>>("automation_history_host_logs", { historyId }),
    automationHistoryExportPackage: (historyId: string, zipPath: string) =>
      invoke<void>("automation_history_export_package", { historyId, zipPath }),
    automationHostAudit: (historyId?: string | null, hostIp?: string | null, limit = 500) =>
      invoke<HostAuditRecord[]>("automation_host_audit", {
        historyId: historyId || null,
        hostIp: hostIp || null,
        limit,
      }),
    automationHistoryRetryUpload: (historyId: string, serverUrl: string) =>
      invoke<void>("automation_history_retry_upload", { historyId, serverUrl }),
    automationRun: (input: RunTaskInput) => invoke<RunInfo>("automation_run", { input }),
    automationStop: (runId: string) => invoke<void>("automation_stop", { runId }),
    automationRunsList: () => invoke<RunInfo[]>("automation_runs_list"),
    aiConfigGet: () => invoke<AiConfigView>("ai_config_get"),
    aiConfigSave: (config: AiConfig) => invoke<AiConfigView>("ai_config_save", { config }),
    aiInventorySync: (inventory: AiInventory) => invoke<void>("ai_inventory_sync", { inventory }),
    aiOllamaModels: (baseUrl?: string | null) =>
      invoke<AiOllamaModel[]>("ai_ollama_models", { baseUrl: baseUrl ?? null }),
    aiOllamaPullModel: (model: string, baseUrl?: string | null) =>
      invoke<string>("ai_ollama_pull_model", { model, baseUrl: baseUrl ?? null }),
    aiMcpHttpStatus: () => invoke<AiMcpHttpStatus>("ai_mcp_http_status"),
    aiTestConnection: (provider?: AiProviderConfig | null, profileId?: string | null) =>
      invoke<string>("ai_test_connection", {
        provider: provider ?? null,
        profileId: profileId ?? null,
      }),
    aiChatSend: (request: AiChatRequest) => invoke<AiChatStart>("ai_chat_send", { request }),
    aiChatSteer: (runId: string, message: string, attachments: AiAttachment[] = []) =>
      invoke<void>("ai_chat_steer", { runId, message, attachments }),
    aiChatStop: (runId: string) => invoke<boolean>("ai_chat_stop", { runId }),
    aiApprovalRespond: (runId: string, callId: string, approved: boolean) =>
      invoke<boolean>("ai_approval_respond", { runId, callId, approved }),
    aiConversationsList: () => invoke<AiConversationSummary[]>("ai_conversations_list"),
    aiConversationGet: (id: string) => invoke<AiConversationDetail>("ai_conversation_get", { id }),
    aiConversationDelete: (id: string) => invoke<void>("ai_conversation_delete", { id }),
    aiConversationCompact: (id: string) =>
      invoke<AiCompactResult>("ai_conversation_compact", { id }),
    aiAuditList: (limit?: number) =>
      invoke<AiAuditRecord[]>("ai_audit_list", { limit: limit ?? null }),
    aiReportsList: (query?: string) =>
      invoke<AiReportSummary[]>("ai_reports_list", { query: query ?? null }),
    aiReportGet: (id: string) => invoke<AiReportDetail>("ai_report_get", { id }),
    aiReportDelete: (id: string) => invoke<void>("ai_report_delete", { id }),
    aiDiagnosticsList: (limit?: number) =>
      invoke<AiDiagnosticRecord[]>("ai_diagnostics_list", { limit: limit ?? null }),
    aiDiagnosticsClear: () => invoke<void>("ai_diagnostics_clear"),
    on: async <K extends AppEventName>(
      event: K,
      handler: (payload: AppEventMap[K]) => void,
    ): Promise<() => void> => listen<AppEventMap[K]>(event, (message) => handler(message.payload)),
  };
}

export const ipc: IpcApi = isTauri() ? createTauriBridge() : createDemoBridge();
export const isDemoMode = ipc.mode === "demo";
