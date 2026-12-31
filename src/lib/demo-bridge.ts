import type { AppEventMap, AppEventName, IpcApi } from "@/types/commands";
import type {
  AiAttachment,
  AiAuditRecord,
  AiChatRequest,
  AiChatStart,
  AiConfig,
  AiConfigView,
  AiInventory,
  AiOllamaModel,
  AiMcpHttpStatus,
  AiConversationDetail,
  AiConversationSummary,
  AiProviderConfig,
  AiReportDetail,
  AiReportSummary,
} from "@/types/ai";
import { parse as parseYaml } from "yaml";
import { normalizeAiConfig } from "./ai-context";
import type {
  AutomationProject,
  AutomationProjectInput,
  HistoryPage,
  HistoryRecord,
  HostAuditRecord,
  PackageSource,
  RunInfo,
  RunTaskInput,
  RunSummary,
  TaskGroup,
  TaskList,
  TaskSaved,
} from "@/types/automation";
import type {
  AddressScanInput,
  BaudScanInput,
  ByteOrder,
  CustomWriteInput,
  DataType,
  Definition,
  DefinitionInput,
  DefinitionSnapshot,
  Frame,
  NetworkScanInput,
  NetworkStartInput,
  NetworkState,
  NewSessionInput,
  RawSendInput,
  RegisterPoint,
  RegisterValue,
  ScanKind,
  ScanProgress,
  ScanResult,
  SerialPortInfo,
  Session,
  SessionAccent,
  SessionStatusEvent,
  SlaveIdScanInput,
  SlaveValueInput,
  UpdateSessionInput,
  WorkspaceSnapshot,
} from "@/types/models";
import {
  applyByteOrder,
  buildDecodedFrame,
  floatToWords,
  mbapFrame,
  readRequestPdu,
  readResponsePdu,
  rtuFrame,
  uint16Words,
  wordsToDataBytes,
  writeSingleRequestPdu,
} from "./demo-codec";
import type {
  DbCell,
  DbConnectInput,
  DbConnectionState,
  DbCompareInput,
  DbCreateDatabaseInput,
  DbDatabase,
  DbDataCompareInput,
  DbDataCompareResult,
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
  ArpEntry,
  ArpScanInput,
  ArpScanResult,
  ContinuousPingInput,
  DiscoveryInput,
  DiscoveryResult,
  DnsQueryInput,
  FsListInput,
  FsListResult,
  FileServerEntry,
  FileServerStartInput,
  FileServerStatus,
  HashInput,
  SearchInput,
  DnsResult,
  HttpRequestInput,
  HttpResponse,
  MqttBrokerInput,
  MqttPublishInput,
  MqttSubscribeInput,
  PingInput,
  PingHostResult,
  PortListInput,
  PortListResult,
  PublicIpInfo,
  RenameInput,
  RenameResult,
  McpToolDescriptor,
  SnmpInput,
  SnmpResult,
  SpeedTestInput,
  SpeedTestResult,
  SshConnectInput,
  SshDownloadInput,
  SshFileEntry,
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
  TelnetTestInput,
  TextConvertInput,
  TextConvertResult,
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
import { resolvePoints } from "./definition";
import { formatFunctionCode, formatNumber, snapshotKey } from "./format";
import { encodeRawPayload } from "./raw-send";

const TICK_MS = 720;

function demoWait(ms = 220): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
const MAX_FRAME_HISTORY = 400;

type AnyHandler = (payload: unknown) => void;

function clone<T>(value: T): T {
  try {
    return structuredClone(value);
  } catch {
    // Vue reactive proxies are not structured-cloneable; JSON keeps the demo
    // bridge usable when dialogs pass reactive mapping objects through IPC.
    return JSON.parse(JSON.stringify(value)) as T;
  }
}

function spanOf(dataType: DataType): number {
  switch (dataType) {
    case "i32":
    case "u32":
    case "f32":
      return 2;
    case "i64":
    case "u64":
    case "f64":
      return 4;
    default:
      return 1;
  }
}

function valueCount(definition: Definition): number {
  return Math.max(1, Math.floor(definition.quantity / spanOf(definition.dataType)));
}

function parseDemoRegister(text: string): number {
  const cleaned = text.trim().replace(/_/g, "");
  const value = cleaned.toLowerCase().startsWith("0x")
    ? Number.parseInt(cleaned.slice(2), 16)
    : Number(cleaned);
  if (!Number.isInteger(value) || value < 0 || value > 0xffff) {
    throw new Error(`无法解析寄存器值「${text}」，请输入 0–65535 或 0x0000–0xFFFF`);
  }
  return value;
}

function encodeSlaveWords(input: SlaveValueInput): number[] {
  const order = input.byteOrder;
  const text = input.value.trim();
  if (!text) throw new Error("请输入写入值");
  const numeric = Number(text.replace(/,/g, ""));
  const bytesToWords = (bytes: number[]): number[] => {
    const padded = bytes.length % 2 === 0 ? bytes : [...bytes, 0];
    const words: number[] = [];
    for (let index = 0; index < padded.length; index += 2) {
      words.push(((padded[index] ?? 0) << 8) | (padded[index + 1] ?? 0));
    }
    return applyByteOrder(words, order);
  };
  const integer = (min: number, max: number): number => {
    if (!Number.isInteger(numeric) || numeric < min || numeric > max) {
      throw new Error(`值需为 ${min}–${max} 的整数`);
    }
    return numeric;
  };

  switch (input.dataType) {
    case "bool":
      return [parseDemoCoil(text) ? 1 : 0];
    case "u8":
      return bytesToWords([integer(0, 0xff)]);
    case "i8":
      return bytesToWords([integer(-128, 127) & 0xff]);
    case "u16":
    case "i16":
      return uint16Words(
        integer(input.dataType === "u16" ? 0 : -32768, input.dataType === "u16" ? 0xffff : 32767),
        order,
      );
    case "u32":
    case "i32": {
      const value = integer(
        input.dataType === "u32" ? 0 : -2147483648,
        input.dataType === "u32" ? 4294967295 : 2147483647,
      );
      const buffer = new ArrayBuffer(4);
      const view = new DataView(buffer);
      if (input.dataType === "u32") view.setUint32(0, value, false);
      else view.setInt32(0, value, false);
      return bytesToWords(Array.from(new Uint8Array(buffer)));
    }
    case "f32":
      if (!Number.isFinite(numeric)) throw new Error("请输入有效数字");
      return floatToWords(numeric, order);
    case "u64":
    case "i64": {
      const big = BigInt(integer(Number.MIN_SAFE_INTEGER, Number.MAX_SAFE_INTEGER));
      const buffer = new ArrayBuffer(8);
      const view = new DataView(buffer);
      if (input.dataType === "u64") view.setBigUint64(0, big, false);
      else view.setBigInt64(0, big, false);
      return bytesToWords(Array.from(new Uint8Array(buffer)));
    }
    case "f64": {
      if (!Number.isFinite(numeric)) throw new Error("请输入有效数字");
      const buffer = new ArrayBuffer(8);
      new DataView(buffer).setFloat64(0, numeric, false);
      return bytesToWords(Array.from(new Uint8Array(buffer)));
    }
    case "hex": {
      const hex = text.replace(/^0x/i, "").replace(/[^0-9a-f]/gi, "");
      if (!hex.length) throw new Error("请输入十六进制字节");
      const padded = hex.length % 2 === 0 ? hex : `0${hex}`;
      const bytes = Array.from({ length: padded.length / 2 }, (_, index) =>
        Number.parseInt(padded.slice(index * 2, index * 2 + 2), 16),
      );
      return bytesToWords(bytes);
    }
    case "bin": {
      const bits = text.replace(/[^01]/g, "");
      if (!bits.length) throw new Error("请输入二进制位");
      const bytes: number[] = [];
      for (let index = 0; index < bits.length; index += 8) {
        const chunk = bits.slice(index, index + 8).padEnd(8, "0");
        bytes.push(Number.parseInt(chunk, 2));
      }
      return bytesToWords(bytes);
    }
    case "ascii":
      return bytesToWords(Array.from(new TextEncoder().encode(text)));
    default:
      throw new Error("不支持的数据类型");
  }
}

function parseDemoCoil(text: string): boolean {
  switch (text.trim().toLowerCase()) {
    case "1":
    case "on":
    case "true":
      return true;
    case "0":
    case "off":
    case "false":
      return false;
    default:
      throw new Error(`无法解析线圈值「${text}」，请输入 0/1 或 ON/OFF`);
  }
}

function makeDefinition(
  id: string,
  name: string,
  startAddress: number,
  quantity: number,
  dataType: DataType,
  byteOrder: ByteOrder,
  intervalMs: number,
  aliases: Record<number, string>,
  slaveId = 1,
): Definition {
  const definition: Definition = {
    id,
    name,
    functionCode: 3,
    slaveId,
    startAddress,
    quantity,
    dataType,
    byteOrder,
    intervalMs,
    enabled: true,
    aliases,
    points: [],
  };
  return { ...definition, points: resolvePoints(definition) };
}

function createDemoSessions(): Session[] {
  const now = Date.now();
  return [
    {
      id: "plc-01",
      name: "PLC-01 · 产线 A",
      role: "master",
      transport: "tcp",
      framing: "mbap",
      endpoint: "192.168.1.10:502",
      status: "connected",
      polling: true,
      accent: "signal",
      stats: { tx: 12684, rx: 12681, errors: 3, latencyMs: 8.4 },
      startedAt: now - 1000 * 60 * 128,
      definitions: [
        makeDefinition("d-plc-main", "保持寄存器 · 主表", 0, 16, "u16", "abcd", 760, {
          0: "电机温度 ×10",
          1: "出口压力 ×100",
          2: "流量设定",
          3: "运行状态",
          4: "报警字",
          5: "产量计数",
          6: "母线电压 ×10",
          7: "负载率 %",
        }),
        makeDefinition("d-plc-float", "工艺参数 · 浮点", 100, 8, "f32", "cdab", 1100, {
          100: "介质温度 ℃",
          102: "系统压力 bar",
          104: "瞬时流量 L/min",
          106: "目标值",
        }),
      ],
    },
    {
      id: "rtu-485",
      name: "RTU-485 · 变频器",
      role: "master",
      transport: "serial",
      framing: "rtu",
      endpoint: "COM3 · 9600 8N1",
      status: "connected",
      polling: true,
      accent: "rx",
      stats: { tx: 4281, rx: 4280, errors: 1, latencyMs: 21.7 },
      startedAt: now - 1000 * 60 * 54,
      definitions: [
        makeDefinition(
          "d-rtu-speed",
          "输出频率 · 变频器",
          0,
          6,
          "u16",
          "badc",
          1480,
          {
            0: "输出频率 ×100",
            1: "输出电流 ×10",
            2: "直流母线",
            3: "运行命令",
            4: "故障码",
            5: "累计运行 h",
          },
          2,
        ),
        makeDefinition(
          "d-rtu-temp",
          "模块温度",
          20,
          4,
          "u16",
          "abcd",
          2100,
          { 20: "IGBT 温度", 21: "环境温度", 22: "风扇转速", 23: "状态" },
          2,
        ),
      ],
    },
    {
      id: "sim-01",
      name: "模拟器 · 从站",
      role: "slave",
      transport: "tcp",
      framing: "mbap",
      endpoint: "0.0.0.0:5020",
      status: "connected",
      polling: false,
      accent: "sim",
      stats: { tx: 0, rx: 1842, errors: 0, latencyMs: 0 },
      startedAt: now - 1000 * 60 * 18,
      definitions: [
        makeDefinition(
          "d-sim-map",
          "保持寄存器映射",
          0,
          16,
          "u16",
          "abcd",
          900,
          {
            0: "设定温度 ×10",
            1: "设定压力 ×100",
            2: "运行模式",
            3: "心跳计数",
            4: "报警字",
            5: "产品计数",
          },
          10,
        ),
      ],
    },
  ];
}

interface GeneratedValue {
  words: number[];
  formatted: string;
  numeric: number | null;
}

const FLOAT_BASES = [23.46, 4.82, 126.5, 24.0, 0.75, 1.4, 36.8, 8.15];
const INTEGER_BASES = [1180, 348, 760, 1, 0, 48213, 2284, 67, 3120, 445, 918, 12];
const SIM_BASES = [2350, 482, 2, 1841, 0, 17620, 3010, 12];

function generateValue(
  definition: Definition,
  index: number,
  tick: number,
  seed: number,
): GeneratedValue {
  const address = definition.startAddress + index * spanOf(definition.dataType);
  const phase = tick * 0.55 + index * 0.9 + seed;

  if (definition.dataType === "f32" || definition.dataType === "f64") {
    const base = FLOAT_BASES[(index + address) % FLOAT_BASES.length] ?? 10;
    const value = base + Math.sin(phase) * base * 0.035 + (Math.random() - 0.5) * 0.018;
    return {
      words: floatToWords(value, definition.byteOrder),
      formatted: value.toFixed(Math.abs(value) >= 100 ? 1 : 2),
      numeric: value,
    };
  }

  let base = INTEGER_BASES[index % INTEGER_BASES.length] ?? 100 + ((address * 37) % 900);
  if (definition.id === "d-sim-map") base = SIM_BASES[index % SIM_BASES.length] ?? 0;
  if (definition.id === "d-rtu-temp") base = [72, 31, 1840, 1][index % 4] ?? 0;

  const drift = Math.sin(phase) * Math.max(4, base * 0.018);
  const counterBump = index === 5 ? tick % 1000 : 0;
  const value = Math.max(0, Math.round(base + drift + counterBump));
  return {
    words: uint16Words(value, definition.byteOrder),
    formatted: formatNumber(value),
    numeric: value,
  };
}

export function createDemoBridge(): IpcApi {
  const sessions = createDemoSessions();
  const listeners = new Map<AppEventName, Set<AnyHandler>>();
  const demoDbSessions = new Map<
    string,
    { state: DbConnectionState; engine: "mysql" | "sqlite"; database: string }
  >();
  const demoDbExtraDatabases: string[] = [];
  const demoSshFileContents = new Map<string, string>();
  const demoLocalFiles = new Map<string, string>();
  const demoSshSessions = new Map<
    string,
    {
      state: SshSessionState;
      cwd: string;
      pending: string;
      cursor: number;
      output: string;
    }
  >();
  const latestSnapshots = new Map<string, DefinitionSnapshot>();
  const lastRun = new Map<string, number>();
  const transactions = new Map<string, number>();
  let frameSeq = 4200;
  let tick = 0;
  let timer: ReturnType<typeof setInterval> | null = null;
  const scanTimers = new Map<string, ReturnType<typeof setInterval>>();
  const scanMeta = new Map<
    string,
    { kind: ScanKind; total: number; done: number; found: number }
  >();
  let scanSequence = 0;
  let debugSessionId: string | null = null;
  let debugTimer: ReturnType<typeof setInterval> | null = null;
  let debugHeartbeat = 0;
  const demoNetworks = new Map<string, NetworkState>();
  const networkEchoTimers = new Map<string, ReturnType<typeof setTimeout>>();

  function emit<K extends AppEventName>(event: K, payload: AppEventMap[K]): void {
    listeners.get(event)?.forEach((handler) => handler(payload));
  }

  function sessionById(sessionId: string): Session {
    const session = sessions.find((candidate) => candidate.id === sessionId);
    if (!session) throw new Error(`会话不存在: ${sessionId}`);
    return session;
  }

  function emitDebug(sessionId: string, direction: "tx" | "rx", data: number[]): void {
    emit("debug:data", { sessionId, direction, data, timestamp: Date.now() });
  }

  function stopDebugLoop(notify: boolean): void {
    if (debugTimer) {
      clearInterval(debugTimer);
      debugTimer = null;
    }
    const sessionId = debugSessionId;
    debugSessionId = null;
    if (notify && sessionId) {
      emit("debug:state", { sessionId, active: false });
    }
  }

  function statusPayload(session: Session): SessionStatusEvent {
    return {
      sessionId: session.id,
      status: session.status,
      polling: session.polling,
      stats: { ...session.stats },
    };
  }

  function nextTransaction(sessionId: string): number {
    const value = ((transactions.get(sessionId) ?? 0) + 1) & 0xffff;
    transactions.set(sessionId, value);
    return value;
  }

  function mappingValue(
    definition: Definition,
    point: RegisterPoint,
    index: number,
    currentTick: number,
  ): RegisterValue {
    const generated = generateValue(
      {
        ...definition,
        startAddress: point.address,
        dataType: point.dataType,
        byteOrder: point.byteOrder,
      },
      0,
      currentTick,
      point.address * 0.13 + definition.slaveId,
    );
    const simulator = point.simulator;
    if (!simulator) {
      return {
        address: point.address,
        words: generated.words,
        formatted: generated.formatted,
        numeric: generated.numeric,
      };
    }
    const span = simulator.max - simulator.min;
    let numeric = simulator.min;
    if (simulator.enabled) {
      if (simulator.mode === "increment") {
        const steps = Math.max(1, Math.floor(span) + 1);
        numeric = simulator.min + ((Math.floor(currentTick / 3) + index) % steps);
      } else if (simulator.mode === "decrement") {
        const steps = Math.max(1, Math.floor(span) + 1);
        numeric = simulator.max - ((Math.floor(currentTick / 3) + index) % steps);
      } else if (simulator.mode === "random") {
        numeric = simulator.min + Math.random() * span;
      }
    }
    numeric = Math.min(simulator.max, Math.max(simulator.min, numeric));
    if (point.dataType === "bool") {
      const on = numeric >= 0.5;
      return {
        address: point.address,
        words: [on ? 1 : 0],
        formatted: on ? "ON" : "OFF",
        numeric: on ? 1 : 0,
      };
    }
    if (point.dataType === "f32") {
      return {
        address: point.address,
        words: floatToWords(numeric, point.byteOrder),
        formatted: numeric.toFixed(2),
        numeric,
      };
    }
    if (point.dataType === "f64" || point.dataType === "i64" || point.dataType === "u64") {
      return {
        address: point.address,
        words: generated.words,
        formatted: formatNumber(Math.round(numeric)),
        numeric,
      };
    }
    const rounded = Math.round(numeric);
    return {
      address: point.address,
      words: uint16Words(((rounded % 0x10000) + 0x10000) % 0x10000, point.byteOrder),
      formatted: formatNumber(rounded),
      numeric,
    };
  }

  function snapshotFor(
    session: Session,
    definition: Definition,
    currentTick = tick,
  ): DefinitionSnapshot {
    if (session.role === "slave" && definition.points.length) {
      return {
        sessionId: session.id,
        definitionId: definition.id,
        timestamp: Date.now(),
        values: definition.points.map((point, index) =>
          mappingValue(definition, point, index, currentTick),
        ),
        latencyMs: 0,
      };
    }
    const count = Math.min(valueCount(definition), 32);
    const seed = definition.startAddress * 0.13 + definition.slaveId;
    const values: RegisterValue[] = Array.from({ length: count }, (_, index) => {
      const generated = generateValue(definition, index, currentTick, seed);
      return {
        address: definition.startAddress + index * spanOf(definition.dataType),
        words: generated.words,
        formatted: generated.formatted,
        numeric: generated.numeric,
      };
    });
    const jitter =
      definition.id === "d-sim-map"
        ? 0
        : Math.max(1, session.stats.latencyMs + (Math.random() - 0.5) * 3.4);
    return {
      sessionId: session.id,
      definitionId: definition.id,
      timestamp: Date.now(),
      values,
      latencyMs: Number(jitter.toFixed(1)),
    };
  }

  function storeSnapshot(snapshot: DefinitionSnapshot): void {
    latestSnapshots.set(snapshotKey(snapshot.sessionId, snapshot.definitionId), snapshot);
  }

  function emitSnapshot(
    session: Session,
    definition: Definition,
    currentTick = tick,
  ): DefinitionSnapshot {
    const snapshot = snapshotFor(session, definition, currentTick);
    storeSnapshot(snapshot);
    emit("session:data", snapshot);
    return snapshot;
  }

  function makeFrame(
    session: Session,
    direction: "tx" | "rx",
    raw: number[],
    summary: string,
    latencyMs?: number,
  ): Frame {
    frameSeq += 1;
    return {
      seq: frameSeq,
      sessionId: session.id,
      timestamp: Date.now() + (direction === "rx" ? Math.round(latencyMs ?? 0) : 0),
      direction,
      raw,
      decoded: buildDecodedFrame(session.framing, raw),
      summary,
      latencyMs,
      status: "ok",
    };
  }

  function buildReadFrames(
    session: Session,
    definition: Definition,
    snapshot: DefinitionSnapshot,
  ): Frame[] {
    const transactionId = nextTransaction(session.id);
    const requestPdu = readRequestPdu(
      definition.startAddress,
      definition.quantity,
      definition.functionCode,
    );
    const dataBytes = snapshot.values.flatMap((value) => wordsToDataBytes(value.words));
    const responsePdu = readResponsePdu(definition.functionCode, dataBytes);
    const requestRaw =
      session.framing === "mbap"
        ? mbapFrame(transactionId, definition.slaveId, requestPdu)
        : rtuFrame(definition.slaveId, requestPdu);
    const responseRaw =
      session.framing === "mbap"
        ? mbapFrame(transactionId, definition.slaveId, responsePdu)
        : rtuFrame(definition.slaveId, responsePdu);
    const fc = formatFunctionCode(definition.functionCode);
    return [
      makeFrame(
        session,
        "tx",
        requestRaw,
        `${fc} · 从站 ${definition.slaveId} · ${definition.startAddress} × ${definition.quantity}`,
      ),
      makeFrame(
        session,
        "rx",
        responseRaw,
        `${fc} · ${snapshot.values.length} 值 · ${snapshot.values.length * spanOf(definition.dataType)} 寄存器`,
        snapshot.latencyMs,
      ),
    ];
  }

  function buildWriteFrames(
    session: Session,
    definition: Definition,
    address: number,
    words: number[],
  ): Frame[] {
    const transactionId = nextTransaction(session.id);
    const span = spanOf(definition.dataType);
    const requestPdu =
      span === 1
        ? writeSingleRequestPdu(address, words[0] ?? 0)
        : [
            0x10,
            (address >> 8) & 0xff,
            address & 0xff,
            0,
            span,
            span * 2,
            ...wordsToDataBytes(words),
          ];
    const responsePdu =
      span === 1 ? requestPdu : [0x10, (address >> 8) & 0xff, address & 0xff, 0, span];
    const requestRaw =
      session.framing === "mbap"
        ? mbapFrame(transactionId, definition.slaveId, requestPdu)
        : rtuFrame(definition.slaveId, requestPdu);
    const responseRaw =
      session.framing === "mbap"
        ? mbapFrame(transactionId, definition.slaveId, responsePdu)
        : rtuFrame(definition.slaveId, responsePdu);
    const label = span === 1 ? "FC06" : "FC16";
    return [
      makeFrame(session, "tx", requestRaw, `${label} · 写入 ${address} · ${words.length} 寄存器`),
      makeFrame(session, "rx", responseRaw, `${label} · 写入确认`, 2 + Math.random() * 4),
    ];
  }

  function runSessionTick(session: Session, currentTick: number): void {
    const now = Date.now();
    const frames: Frame[] = [];
    let ran = 0;
    for (const definition of session.definitions) {
      if (!definition.enabled) continue;
      const last = lastRun.get(definition.id) ?? 0;
      if (now - last < definition.intervalMs) continue;
      lastRun.set(definition.id, now);
      const snapshot = emitSnapshot(session, definition, currentTick);
      frames.push(...buildReadFrames(session, definition, snapshot));
      ran += 1;
    }
    if (!frames.length) return;
    session.stats.tx += ran;
    session.stats.rx += ran;
    session.stats.latencyMs = Number(
      Math.max(1, session.stats.latencyMs + (Math.random() - 0.5) * 0.8).toFixed(1),
    );
    emit("session:frames", { sessionId: session.id, frames: frames.slice(-MAX_FRAME_HISTORY) });
  }

  function onTick(): void {
    tick += 1;
    for (const session of sessions) {
      if (session.role === "slave") {
        if (tick % 2 === 0) {
          const definition = session.definitions[0];
          if (definition) emitSnapshot(session, definition, tick + 5);
        }
        continue;
      }
      if (session.status === "connected" && session.polling) {
        runSessionTick(session, tick);
      }
    }
    if (tick % 4 === 0) {
      for (const session of sessions) emit("session:status", statusPayload(session));
    }
  }

  function start(): void {
    if (timer) return;
    timer = setInterval(onTick, TICK_MS);
    for (const session of sessions) {
      if (session.role === "master" && session.status === "connected") {
        setTimeout(() => runSessionTick(session, tick), 120);
      }
    }
  }

  async function boot(): Promise<WorkspaceSnapshot> {
    start();
    return { sessions: clone(sessions), version: 1, demo: true };
  }

  async function saveTextFile(
    suggestedName: string,
    contents: string,
    format: "csv" | "json" | "md" | "txt" = "csv",
  ): Promise<boolean> {
    const mime =
      format === "json"
        ? "application/json;charset=utf-8"
        : format === "md"
          ? "text/markdown;charset=utf-8"
          : format === "txt"
            ? "text/plain;charset=utf-8"
            : "text/csv;charset=utf-8";
    const blob = new Blob([contents], { type: mime });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = suggestedName;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    return true;
  }

  async function openTextFile(): Promise<string | null> {
    return new Promise((resolve) => {
      const input = document.createElement("input");
      input.type = "file";
      input.accept = ".json,application/json";
      input.style.display = "none";
      input.addEventListener(
        "change",
        () => {
          const file = input.files?.[0];
          if (!file) {
            input.remove();
            resolve(null);
            return;
          }
          const reader = new FileReader();
          reader.onload = () => {
            input.remove();
            resolve(typeof reader.result === "string" ? reader.result : null);
          };
          reader.onerror = () => {
            input.remove();
            resolve(null);
          };
          reader.readAsText(file);
        },
        { once: true },
      );
      document.body.appendChild(input);
      input.click();
    });
  }

  async function listSerialPorts(): Promise<SerialPortInfo[]> {
    return [
      { path: "COM3", label: "USB-SERIAL CH340 (COM3)", manufacturer: "wch.cn" },
      { path: "COM4", label: "FTDI FT232R USB UART (COM4)", manufacturer: "FTDI" },
      { path: "COM7", label: "Prolific USB-to-Serial (COM7)", manufacturer: "Prolific" },
    ];
  }

  async function createSession(input: NewSessionInput): Promise<Session> {
    const role = input.role;
    const accent: SessionAccent =
      role === "slave" ? "sim" : input.transport === "serial" ? "rx" : "signal";
    const id = `demo-${Date.now().toString(36)}`;
    const definition =
      role === "slave"
        ? makeDefinition(
            `${id}-map`,
            "保持寄存器映射",
            0,
            0,
            "u16",
            "abcd",
            900,
            {},
            input.slaveId ?? 10,
          )
        : null;
    const connected = role !== "slave" && input.autoConnect !== false;
    const session: Session = {
      id,
      name: input.name || (role === "slave" ? "模拟器 · 新从站" : "新会话"),
      role,
      transport: input.transport,
      framing: input.framing,
      endpoint: input.endpoint,
      status: connected ? "connected" : "disconnected",
      polling: role === "master" && connected,
      accent,
      stats: { tx: 0, rx: 0, errors: 0, latencyMs: input.transport === "serial" ? 18 : 6 },
      startedAt: Date.now(),
      definitions: definition ? [definition] : [],
      host: input.host,
      port: input.port,
      serialPort: input.serialPort,
      baudRate: input.baudRate,
      dataBits: input.dataBits,
      parity: input.parity,
      stopBits: input.stopBits,
      timeoutMs: input.timeoutMs,
      retries: input.retries,
      interFrameDelayMs: input.interFrameDelayMs,
      autoReconnect: input.autoReconnect,
    };
    sessions.push(session);
    emit("workspace:updated", { sessions: clone(sessions), version: 1, demo: true });
    emit("session:status", statusPayload(session));
    if (definition && session.status === "connected") {
      const snapshot = snapshotFor(session, definition);
      storeSnapshot(snapshot);
      emit("session:data", snapshot);
    }
    setTimeout(() => {
      if (session.role === "master" && session.polling) runSessionTick(session, tick);
    }, 180);
    return clone(session);
  }

  async function deleteSession(sessionId: string): Promise<void> {
    const index = sessions.findIndex((session) => session.id === sessionId);
    if (index < 0) throw new Error("会话不存在");
    if (debugSessionId === sessionId) stopDebugLoop(true);
    sessions.splice(index, 1);
    for (const key of [...latestSnapshots.keys()]) {
      if (key.startsWith(`${sessionId}:`)) latestSnapshots.delete(key);
    }
    emit("workspace:updated", { sessions: clone(sessions), version: 1, demo: true });
  }

  async function connectSession(sessionId: string): Promise<void> {
    if (debugSessionId === sessionId) throw new Error("调试模式进行中，请先关闭调试");
    const session = sessionById(sessionId);
    const definition = session.definitions[0];
    if (session.role === "slave" && (!definition || !definition.points.length)) {
      throw new Error("请先配置至少一个模拟映射，再启动从站监听");
    }
    session.status = "connected";
    session.polling = session.role === "master";
    emit("session:status", statusPayload(session));
    emit("workspace:updated", { sessions: clone(sessions), version: 1, demo: true });
    if (session.role === "master") {
      setTimeout(() => runSessionTick(session, tick), 120);
    } else if (definition) {
      emitSnapshot(session, definition);
    }
  }

  async function disconnectSession(sessionId: string): Promise<void> {
    const session = sessionById(sessionId);
    if (debugSessionId === sessionId) stopDebugLoop(true);
    session.status = "disconnected";
    session.polling = false;
    emit("session:status", statusPayload(session));
    emit("workspace:updated", { sessions: clone(sessions), version: 1, demo: true });
  }

  async function updateSession(sessionId: string, input: UpdateSessionInput): Promise<void> {
    if (debugSessionId === sessionId) throw new Error("调试模式进行中，请先关闭调试");
    const session = sessionById(sessionId);
    session.name = input.name.trim() || session.name;
    session.transport = input.transport;
    session.framing = input.framing;
    session.endpoint = input.endpoint;
    session.host = input.host;
    session.port = input.port;
    session.serialPort = input.serialPort;
    session.baudRate = input.baudRate;
    session.dataBits = input.dataBits;
    session.parity = input.parity;
    session.stopBits = input.stopBits;
    session.timeoutMs = input.timeoutMs;
    session.retries = input.retries;
    session.interFrameDelayMs = input.interFrameDelayMs;
    session.autoReconnect = input.autoReconnect;
    emit("session:status", statusPayload(session));
    emit("workspace:updated", { sessions: clone(sessions), version: 1, demo: true });
  }

  async function writeSlaveValue(sessionId: string, input: SlaveValueInput): Promise<number> {
    const session = sessionById(sessionId);
    if (session.role !== "slave") throw new Error("仅从站模拟会话支持修改模拟值");
    const definition = session.definitions[0];
    if (!definition) throw new Error("从站映射定义缺失");
    const words = encodeSlaveWords(input);
    if (!words.length) throw new Error("写入值为空");
    if (input.address + words.length > 0x10000) {
      throw new Error("写入地址范围超出 65535");
    }
    const snapshot = latestSnapshots.get(snapshotKey(sessionId, definition.id));
    if (!snapshot) return words.length;
    const next = {
      ...snapshot,
      timestamp: Date.now(),
      values: snapshot.values.map((entry) => {
        const offset = entry.address - input.address;
        if (offset < 0 || offset >= words.length) return entry;
        const word = words[offset] ?? 0;
        return {
          ...entry,
          words: [word],
          formatted: formatNumber(word),
          numeric: word,
          stale: false,
          error: undefined,
        };
      }),
    };
    storeSnapshot(next);
    emit("session:data", next);
    return words.length;
  }

  async function setPolling(sessionId: string, enabled: boolean): Promise<void> {
    if (debugSessionId === sessionId && enabled) {
      throw new Error("调试模式进行中，请先关闭调试");
    }
    const session = sessionById(sessionId);
    session.polling = enabled;
    emit("session:status", statusPayload(session));
    if (enabled && session.role === "master") {
      setTimeout(() => runSessionTick(session, tick), 80);
    }
  }

  async function readOnce(sessionId: string, definitionId: string): Promise<void> {
    const session = sessionById(sessionId);
    const definition = session.definitions.find((candidate) => candidate.id === definitionId);
    if (!definition) throw new Error("定义不存在");
    const snapshot = emitSnapshot(session, definition);
    const frames = buildReadFrames(session, definition, snapshot);
    session.stats.tx += 1;
    session.stats.rx += 1;
    emit("session:frames", { sessionId, frames });
    emit("session:status", statusPayload(session));
  }

  async function setDefinitionEnabled(
    sessionId: string,
    definitionId: string,
    enabled: boolean,
  ): Promise<void> {
    const session = sessionById(sessionId);
    const definition = session.definitions.find((candidate) => candidate.id === definitionId);
    if (!definition) throw new Error("定义不存在");
    definition.enabled = enabled;
    if (enabled && session.role === "master" && session.polling) {
      setTimeout(() => runSessionTick(session, tick), 60);
    }
  }

  function emitScanProgress(
    scanId: string,
    kind: ScanKind,
    done: number,
    total: number,
    found: number,
    phase: string,
    finished: boolean,
    error?: string,
  ): void {
    const progress: ScanProgress = {
      scanId,
      kind,
      done,
      total,
      found,
      phase,
      finished,
      ...(error ? { error } : {}),
    };
    emit("scan:progress", progress);
  }

  function finishDemoScan(scanId: string, error?: string): void {
    const interval = scanTimers.get(scanId);
    if (interval) clearInterval(interval);
    scanTimers.delete(scanId);
    const meta = scanMeta.get(scanId);
    scanMeta.delete(scanId);
    if (!meta) return;
    emitScanProgress(
      scanId,
      meta.kind,
      meta.done,
      meta.total,
      meta.found,
      error ? "已取消" : "完成",
      true,
      error,
    );
    emit("scan:done", {
      scanId,
      kind: meta.kind,
      found: meta.found,
      ...(error ? { error } : {}),
    });
  }

  function startDemoScan(
    kind: ScanKind,
    total: number,
    resultAt: (step: number) => Partial<ScanResult> | null,
    stepMs = 90,
  ): Promise<string> {
    scanSequence += 1;
    const scanId = `demo-scan-${scanSequence}`;
    let step = 0;
    let found = 0;
    emitScanProgress(scanId, kind, 0, total, 0, "准备中", false);
    scanMeta.set(scanId, { kind, total, done: 0, found: 0 });
    const interval = setInterval(() => {
      step += 1;
      const partial = resultAt(step);
      if (partial) {
        const status = partial.status ?? "ok";
        if (["ok", "exception", "open"].includes(status)) found += 1;
        const result: ScanResult = {
          scanId,
          kind,
          label: partial.label ?? `#${step}`,
          status,
          detail: partial.detail ?? "演示响应",
          latencyMs: partial.latencyMs ?? Number((3 + Math.random() * 12).toFixed(1)),
          slaveId: partial.slaveId,
          address: partial.address,
          baudRate: partial.baudRate,
          endpoint: partial.endpoint,
          port: partial.port,
          service: partial.service,
          banner: partial.banner,
        };
        emit("scan:result", result);
      }
      scanMeta.set(scanId, { kind, total, done: step, found });
      emitScanProgress(scanId, kind, step, total, found, "扫描中", false);
      if (step >= total) finishDemoScan(scanId);
    }, stepMs);
    scanTimers.set(scanId, interval);
    return Promise.resolve(scanId);
  }

  async function scanSlaveIds(input: SlaveIdScanInput): Promise<string> {
    const total = Math.max(1, input.idEnd - input.idStart + 1);
    const foundIds = new Set<number>([input.idStart, input.idStart + 9, input.idStart + 41]);
    return startDemoScan("slaveId", Math.min(total, 64), (step) => {
      const id = input.idStart + step - 1;
      if (id > input.idEnd) return null;
      if (foundIds.has(id)) {
        return {
          label: `ID ${id}`,
          status: "ok",
          detail: "演示从站响应",
          slaveId: id,
          address: input.address,
        };
      }
      return step % 3 === 0
        ? {
            label: `ID ${id}`,
            status: "timeout",
            detail: "演示超时",
            slaveId: id,
            address: input.address,
          }
        : null;
    });
  }

  async function scanAddresses(input: AddressScanInput): Promise<string> {
    const span = input.endAddress - input.startAddress + 1;
    const blockSize = Math.max(1, input.blockSize);
    const total = Math.max(1, Math.ceil(span / blockSize));
    return startDemoScan(
      "address",
      Math.min(total, 32),
      (step) => {
        if (step % 4 !== 1) return null;
        const start = input.startAddress + (step - 1) * blockSize;
        const end = Math.min(start + blockSize - 1, input.endAddress);
        return {
          label: `${start.toString().padStart(5, "0")}–${end.toString().padStart(5, "0")}`,
          status: "ok",
          detail: `可读 ${end - start + 1} · 非零 ${Math.max(1, (step * 7) % 5)}`,
          address: start,
        };
      },
      110,
    );
  }

  async function scanBaudRates(input: BaudScanInput): Promise<string> {
    const rates = [...new Set(input.baudRates)].slice(0, 20);
    return startDemoScan(
      "baud",
      Math.max(rates.length, 1),
      (step) => {
        const baudRate = rates[step - 1];
        if (baudRate === undefined) return null;
        const ok = baudRate === 9600 || baudRate === 19200;
        return {
          label: `${baudRate} bps`,
          status: ok ? "ok" : "timeout",
          detail: ok ? "演示从站响应" : "无响应",
          slaveId: input.slaveId,
          baudRate,
        };
      },
      240,
    );
  }

  async function scanNetwork(input: NetworkScanInput): Promise<string> {
    const total = 128;
    const ports = input.ports?.length ? [...new Set(input.ports)] : [input.port ?? 502];
    const foundHosts = ["192.168.1.10", "192.168.1.20", "192.168.1.100"];
    const foundSteps = [12, 28, 95];
    return startDemoScan(
      "network",
      total,
      (step) => {
        const hostIndex = foundSteps.indexOf(step);
        if (hostIndex < 0) return null;
        const host = foundHosts[hostIndex] ?? "192.168.1.10";
        const port = ports[hostIndex % ports.length] ?? 502;
        const modbus = input.probeModbus && port === 502;
        return {
          label: `${host}:${port}`,
          status: modbus ? "ok" : "open",
          detail: modbus ? "Modbus 从站响应" : "TCP 端口开放",
          endpoint: `${host}:${port}`,
          port,
          service:
            port === 502 ? "Modbus" : port === 80 ? "HTTP" : port === 443 ? "HTTPS" : undefined,
          banner: input.grabBanner && port !== 502 ? "SSH-2.0-demo" : undefined,
        };
      },
      45,
    );
  }

  async function toolDnsQuery(input: DnsQueryInput): Promise<DnsResult> {
    await demoWait(260);
    if (!input.name.trim()) {
      throw { code: "invalidName", detail: "DNS name is required" };
    }
    const status = input.name.toLowerCase().includes("nxdomain") ? "nxdomain" : "ok";
    const answers =
      status === "nxdomain"
        ? []
        : [
            {
              name: input.name.endsWith(".") ? input.name : `${input.name}.`,
              recordType: input.recordType,
              ttl: 300,
              value:
                input.recordType === "MX"
                  ? "10 mail.demo.local."
                  : input.recordType === "TXT"
                    ? '"v=modbus-tool-demo"'
                    : input.recordType === "AAAA"
                      ? "2001:db8::10"
                      : input.recordType === "PTR"
                        ? "demo.local."
                        : "192.0.2.10",
            },
          ];
    return {
      question: input.name,
      recordType: input.recordType,
      server: input.server?.trim() || "system",
      status,
      elapsedMs: 18.6,
      answers,
    };
  }

  async function toolTelnetTest(input: TelnetTestInput): Promise<TelnetResult> {
    await demoWait(260);
    if (!input.host.trim()) {
      throw { code: "invalidHost", detail: "Host is required" };
    }
    const text = input.port === 23 ? "220 demo telnet ready\r\n" : "SSH-2.0-modbus-tool-demo\r\n";
    return {
      host: input.host,
      port: input.port,
      connected: true,
      latencyMs: 7.8,
      bytesRead: new TextEncoder().encode(text).length,
      text,
      hex: Array.from(new TextEncoder().encode(text))
        .map((byte) => byte.toString(16).padStart(2, "0").toUpperCase())
        .join(" "),
    };
  }

  async function toolArpCapabilities(): Promise<ArpCapabilities> {
    await demoWait(160);
    return {
      native: true,
      npcapAvailable: true,
      elevated: true,
      adapters: [
        {
          name: "{demo-ethernet}",
          description: "Demo Ethernet",
          ip: "192.168.1.10",
          cidr: "192.168.1.0/24",
          mac: "02:00:00:00:00:01",
          npcapName: "\\Device\\NPF_{demo-ethernet}",
        },
      ],
      npcapInterfaces: [
        {
          name: "\\Device\\NPF_{demo-ethernet}",
          description: "Demo Ethernet (Npcap)",
        },
      ],
    };
  }

  async function toolArpScan(input: ArpScanInput): Promise<ArpScanResult> {
    await demoWait(420);
    const base = input.cidr.split("/")[0]?.split(".").slice(0, 3).join(".") ?? "192.168.1";
    const entries: ArpEntry[] = [
      {
        ip: `${base}.1`,
        mac: "02:00:00:00:00:01",
        interface: "Demo Ethernet",
        source: "native" as const,
        replies: 1,
        conflict: false,
      },
      {
        ip: `${base}.20`,
        mac: "02:00:00:00:00:20",
        interface: "Demo Ethernet",
        source: "native" as const,
        replies: 1,
        conflict: false,
      },
    ];
    if (input.enhanced) {
      entries.push({
        ip: `${base}.20`,
        mac: "02:00:00:00:00:21",
        interface: "Demo Ethernet",
        source: "npcap" as const,
        replies: 2,
        conflict: true,
      });
    }
    return {
      cidr: input.cidr,
      elapsedMs: 318.4,
      enhanced: input.enhanced,
      entries,
      conflicts: input.enhanced ? 1 : 0,
    };
  }

  async function toolHashStart(input: HashInput): Promise<string> {
    await demoWait(120);
    if (!input.path.trim()) {
      throw { code: "invalidPath", detail: "Select a file to hash" };
    }
    toolTaskSequence += 1;
    const taskId = `demo-tool-${toolTaskSequence}`;
    toolKinds.set(taskId, "hash");
    let done = 0;
    const total = 8 * 1024 * 1024;
    toolTimers.set(
      taskId,
      setInterval(() => {
        done = Math.min(total, done + 2 * 1024 * 1024);
        emit("tool:event", { event: "hashProgress", taskId, done, total });
        if (done >= total) {
          clearInterval(toolTimers.get(taskId));
          toolTimers.delete(taskId);
          toolKinds.delete(taskId);
          const algorithms = input.algorithms.length ? input.algorithms : ["sha256"];
          emit("tool:event", {
            event: "hashDone",
            taskId,
            result: {
              path: input.path,
              size: total,
              elapsedMs: 186.3,
              values: algorithms.map((algorithm, index) => ({
                algorithm: algorithm.toUpperCase(),
                digest: `${algorithm}-demo-${String(index + 1).repeat(48)}`.slice(0, 64),
              })),
            },
            error: undefined,
          });
        }
      }, 260),
    );
    return taskId;
  }

  async function toolSearchStart(input: SearchInput): Promise<string> {
    await demoWait(120);
    if (!input.folder.trim()) {
      throw { code: "invalidFolder", detail: "Select an existing folder" };
    }
    if (!input.query.trim()) {
      throw { code: "noQuery", detail: "Enter search text" };
    }
    toolTaskSequence += 1;
    const taskId = `demo-tool-${toolTaskSequence}`;
    toolKinds.set(taskId, "search");
    let step = 0;
    const totalFiles = 4;
    const hits = [
      {
        path: `${input.folder}\\src\\main.ts`,
        line: 12,
        column: 8,
        preview: `…const ${input.query} = "demo"…`,
        matched: input.query,
      },
      {
        path: `${input.folder}\\README.md`,
        line: 4,
        column: 1,
        preview: `…${input.query} usage…`,
        matched: input.query,
      },
      {
        path: `${input.folder}\\src\\utils.ts`,
        line: 29,
        column: 14,
        preview: `…return ${input.query}…`,
        matched: input.query,
      },
    ];
    toolTimers.set(
      taskId,
      setInterval(() => {
        step += 1;
        if (step === 2) {
          emit("tool:event", { event: "searchHits", taskId, hits });
        }
        emit("tool:event", {
          event: "searchProgress",
          taskId,
          files: step,
          matches: step >= 2 ? hits.length : 0,
        });
        if (step >= totalFiles) {
          clearInterval(toolTimers.get(taskId));
          toolTimers.delete(taskId);
          toolKinds.delete(taskId);
          emit("tool:event", {
            event: "searchDone",
            taskId,
            files: totalFiles,
            matches: hits.length,
            skipped: 1,
            truncated: false,
          });
        }
      }, 260),
    );
    return taskId;
  }

  async function pickFile(): Promise<string | null> {
    await demoWait(80);
    return "C:\\demo\\modbus-tool-demo.json";
  }

  async function pickDirectory(): Promise<string | null> {
    await demoWait(80);
    return "C:\\demo\\workspace";
  }

  async function readTextFile(_path: string): Promise<string> {
    await demoWait(80);
    return "name: modbus-tool\nversion: 0.6.0\nports:\n  - 502\n  - 1502\n";
  }

  function demoBytesToBase64(text: string): string {
    const bytes = new TextEncoder().encode(text);
    let binary = "";
    for (const byte of bytes) binary += String.fromCharCode(byte);
    return btoa(binary);
  }

  function demoBase64ToText(value: string): string {
    try {
      const binary = atob(value);
      const bytes = new Uint8Array(binary.length);
      for (let index = 0; index < binary.length; index += 1)
        bytes[index] = binary.charCodeAt(index);
      return new TextDecoder().decode(bytes);
    } catch {
      return "";
    }
  }

  async function readFileBase64(path: string): Promise<LocalFileContent> {
    await demoWait(120);
    const text =
      demoLocalFiles.get(path) ?? "server:\n  host: 127.0.0.1\n  port: 8080\n  tls: false\n";
    const data = demoBytesToBase64(text);
    return { path, size: text.length, modifiedMs: Date.now(), data };
  }

  async function writeFileBase64(path: string, data: string): Promise<LocalFileWriteResult> {
    await demoWait(140);
    const text = demoBase64ToText(data);
    demoLocalFiles.set(path, text);
    return { path, bytes: text.length };
  }

  let toolTaskSequence = 0;
  const toolTimers = new Map<string, ReturnType<typeof setInterval>>();
  const toolKinds = new Map<string, "ping" | "traceroute" | "latency" | "hash" | "search">();
  const latencyStats = new Map<string, { sent: number; received: number; rtts: number[] }>();

  async function toolPingStart(input: PingInput): Promise<string> {
    await demoWait(120);
    const targets = input.targets
      .split(/[\s,;]+/)
      .map((target) => target.trim())
      .filter(Boolean)
      .slice(0, 6);
    if (!targets.length) {
      throw { code: "noTargets", detail: "Enter at least one host or CIDR" };
    }
    toolTaskSequence += 1;
    const taskId = `demo-tool-${toolTaskSequence}`;
    toolKinds.set(taskId, "ping");
    const total = targets.length;
    let step = 0;
    emit("tool:event", { event: "pingProgress", taskId, done: 0, total });
    toolTimers.set(
      taskId,
      setInterval(() => {
        const target = targets[step];
        step += 1;
        if (target) {
          const received = step === 2 ? 0 : Math.min(input.count, 2 + (step % 3));
          const result: PingHostResult = {
            host: target,
            address: target.includes("/") ? "192.0.2.10" : target,
            sent: input.count,
            received,
            lossPercent: Math.round(((input.count - received) / input.count) * 1000) / 10,
            minMs: received ? 1.2 + step : undefined,
            avgMs: received ? 2.4 + step : undefined,
            maxMs: received ? 4.1 + step : undefined,
            status: received ? "ok" : "timeout",
            error: received ? undefined : { code: "timeout", detail: "ICMP timeout" },
          };
          emit("tool:event", { event: "pingResult", taskId, result });
        }
        emit("tool:event", {
          event: "pingProgress",
          taskId,
          done: Math.min(step, total),
          total,
        });
        if (step >= total) {
          clearInterval(toolTimers.get(taskId));
          toolTimers.delete(taskId);
          toolKinds.delete(taskId);
          emit("tool:event", {
            event: "pingDone",
            taskId,
            completed: total,
            failed: 1,
            error: undefined,
          });
        }
      }, 260),
    );
    return taskId;
  }

  async function toolTracerouteStart(input: TracerouteInput): Promise<string> {
    await demoWait(120);
    toolTaskSequence += 1;
    const taskId = `demo-tool-${toolTaskSequence}`;
    toolKinds.set(taskId, "traceroute");
    let hop = 0;
    toolTimers.set(
      taskId,
      setInterval(() => {
        hop += 1;
        const reached = hop >= 5;
        emit("tool:event", {
          event: "tracerouteHop",
          taskId,
          hop: {
            hop,
            address: reached ? "192.0.2.10" : `10.0.0.${hop}`,
            hostname: reached ? input.target : `hop-${hop}.demo.local`,
            rttsMs: [1.1 + hop, null, 2.2 + hop],
            status: reached ? "reached" : "ttlExpired",
            reached,
          },
        });
        if (reached) {
          clearInterval(toolTimers.get(taskId));
          toolTimers.delete(taskId);
          toolKinds.delete(taskId);
          emit("tool:event", { event: "tracerouteDone", taskId, reached: true });
        }
      }, 320),
    );
    return taskId;
  }

  async function toolLatencyStart(input: ContinuousPingInput): Promise<string> {
    await demoWait(120);
    if (!input.host.trim()) {
      throw { code: "invalidHost", detail: "Target host is required" };
    }
    toolTaskSequence += 1;
    const taskId = `demo-tool-${toolTaskSequence}`;
    toolKinds.set(taskId, "latency");
    let seq = 0;
    let sent = 0;
    let received = 0;
    const rtts: number[] = [];
    toolTimers.set(
      taskId,
      setInterval(
        () => {
          seq += 1;
          sent += 1;
          const lost = seq % 11 === 0 || seq % 17 === 0;
          const base = 12 + Math.sin(seq / 3) * 4;
          const rtt = lost ? undefined : Math.round((base + Math.random() * 6) * 10) / 10;
          if (rtt !== undefined) {
            received += 1;
            rtts.push(rtt);
          }
          const stats = latencyStats.get(taskId);
          if (stats) {
            stats.sent = sent;
            stats.received = received;
          }
          emit("tool:event", {
            event: "latencySample",
            taskId,
            sample: {
              taskId,
              timestampMs: Date.now(),
              address: input.host.includes(".") ? input.host : "192.0.2.10",
              status: lost ? "timeout" : "ok",
              rttMs: rtt,
              seq,
            },
          });
        },
        Math.max(200, input.intervalMs),
      ),
    );
    latencyStats.set(taskId, { sent, received, rtts });
    return taskId;
  }

  async function toolTaskCancel(taskId: string): Promise<boolean> {
    const timer = toolTimers.get(taskId);
    if (!timer) return false;
    clearInterval(timer);
    toolTimers.delete(taskId);
    const kind = toolKinds.get(taskId);
    toolKinds.delete(taskId);
    if (kind === "traceroute") {
      emit("tool:event", {
        event: "tracerouteDone",
        taskId,
        reached: false,
        error: { code: "cancelled", detail: "Task cancelled" },
      });
    } else if (kind === "latency") {
      const stats = latencyStats.get(taskId) ?? { sent: 0, received: 0, rtts: [] };
      latencyStats.delete(taskId);
      emit("tool:event", {
        event: "latencyDone",
        taskId,
        sent: stats.sent,
        received: stats.received,
        lost: stats.sent - stats.received,
        minMs: stats.rtts.length ? Math.min(...stats.rtts) : undefined,
        avgMs: stats.rtts.length
          ? Math.round(
              (stats.rtts.reduce((sum, value) => sum + value, 0) / stats.rtts.length) * 10,
            ) / 10
          : undefined,
        maxMs: stats.rtts.length ? Math.max(...stats.rtts) : undefined,
        error: { code: "cancelled", detail: "Task cancelled" },
      });
    } else if (kind === "hash") {
      emit("tool:event", {
        event: "hashDone",
        taskId,
        error: { code: "cancelled", detail: "Task cancelled" },
      });
    } else if (kind === "search") {
      emit("tool:event", {
        event: "searchDone",
        taskId,
        files: 0,
        matches: 0,
        skipped: 0,
        truncated: false,
        error: { code: "cancelled", detail: "Task cancelled" },
      });
    } else {
      emit("tool:event", {
        event: "pingDone",
        taskId,
        completed: 0,
        failed: 0,
        error: { code: "cancelled", detail: "Task cancelled" },
      });
    }
    return true;
  }

  async function toolHttpRequest(input: HttpRequestInput): Promise<HttpResponse> {
    await demoWait(320);
    if (!/^https?:\/\//i.test(input.url.trim())) {
      throw { code: "invalidUrl", detail: "Only http and https URLs are supported" };
    }
    const ok = !input.url.includes("/404");
    const body =
      input.method === "HEAD"
        ? ""
        : JSON.stringify(
            {
              demo: true,
              method: input.method,
              url: input.url,
              bodyMode: input.bodyMode,
              receivedBody: input.body ?? null,
              formFields: input.formFields,
              uploadedFile: input.uploadPath ?? null,
            },
            null,
            2,
          );
    return {
      status: ok ? 200 : 404,
      statusText: ok ? "OK" : "Not Found",
      finalUrl: input.url,
      elapsedMs: 32.4,
      headers: [
        { name: "content-type", value: "application/json; charset=utf-8" },
        { name: "x-modbus-tool-demo", value: "1" },
      ],
      body,
      bodyBytes: new TextEncoder().encode(body).length,
      truncated: false,
      contentType: "application/json; charset=utf-8",
      binary: false,
    };
  }

  async function cancelScan(scanId: string): Promise<void> {
    const interval = scanTimers.get(scanId);
    if (interval) clearInterval(interval);
    scanTimers.delete(scanId);
    finishDemoScan(scanId, "扫描已取消");
  }

  async function createDefinition(sessionId: string, input: DefinitionInput): Promise<Definition> {
    const session = sessionById(sessionId);
    const draft: Definition = {
      ...input,
      id: `demo-def-${Date.now().toString(36)}`,
      dataType: input.functionCode === 1 || input.functionCode === 2 ? "bool" : input.dataType,
      points: input.points ?? [],
    };
    const definition: Definition = {
      ...draft,
      points: draft.points.length ? draft.points : resolvePoints(draft),
    };
    session.definitions.push(definition);
    emit("workspace:updated", { sessions: clone(sessions), version: 1, demo: true });
    return clone(definition);
  }

  async function updateDefinition(
    sessionId: string,
    definitionId: string,
    input: DefinitionInput,
  ): Promise<Definition> {
    const session = sessionById(sessionId);
    const index = session.definitions.findIndex((definition) => definition.id === definitionId);
    if (index < 0) throw new Error("定义不存在");
    const draft: Definition = {
      ...input,
      id: definitionId,
      dataType: input.functionCode === 1 || input.functionCode === 2 ? "bool" : input.dataType,
      points: input.points ?? [],
    };
    const definition: Definition = {
      ...draft,
      points: draft.points.length ? draft.points : resolvePoints(draft),
    };
    session.definitions[index] = definition;
    lastRun.delete(definitionId);
    if (session.role === "slave" && session.status === "connected") {
      if (!definition.points.length) {
        session.status = "disconnected";
        session.polling = false;
      } else {
        emitSnapshot(session, definition);
      }
      emit("session:status", statusPayload(session));
    }
    emit("workspace:updated", { sessions: clone(sessions), version: 1, demo: true });
    return clone(definition);
  }

  async function deleteDefinition(sessionId: string, definitionId: string): Promise<void> {
    const session = sessionById(sessionId);
    const index = session.definitions.findIndex((definition) => definition.id === definitionId);
    if (index < 0) throw new Error("定义不存在");
    session.definitions.splice(index, 1);
    lastRun.delete(definitionId);
    latestSnapshots.delete(snapshotKey(sessionId, definitionId));
    emit("workspace:updated", { sessions: clone(sessions), version: 1, demo: true });
  }

  async function writeRegister(
    sessionId: string,
    definitionId: string,
    address: number,
    value: string,
  ): Promise<void> {
    const session = sessionById(sessionId);
    const definition = session.definitions.find((candidate) => candidate.id === definitionId);
    if (!definition) throw new Error("定义不存在");

    let words: number[];
    let formatted: string;
    let numeric: number | null;
    if (definition.dataType === "f32" || definition.dataType === "f64") {
      const parsed = Number(value);
      if (!Number.isFinite(parsed)) throw new Error("请输入有效数字");
      words = floatToWords(parsed, definition.byteOrder);
      formatted = parsed.toFixed(2);
      numeric = parsed;
    } else {
      const parsed = Number(value.replace(/,/g, ""));
      if (!Number.isFinite(parsed)) throw new Error("请输入有效数字");
      const rounded = Math.max(0, Math.min(0xffff, Math.round(parsed)));
      words = uint16Words(rounded, definition.byteOrder);
      formatted = formatNumber(rounded);
      numeric = rounded;
    }

    const key = snapshotKey(sessionId, definitionId);
    const snapshot = latestSnapshots.get(key) ?? snapshotFor(session, definition);
    const target = snapshot.values.find((entry) => entry.address === address);
    if (!target) throw new Error("地址不在当前定义范围内");
    target.words = words;
    target.formatted = formatted;
    target.numeric = numeric;
    snapshot.timestamp = Date.now();
    storeSnapshot(snapshot);
    emit("session:data", snapshot);

    const frames = buildWriteFrames(session, definition, address, words);
    session.stats.tx += 1;
    session.stats.rx += 1;
    emit("session:frames", { sessionId, frames });
    emit("session:status", statusPayload(session));
  }

  async function startDebug(sessionId: string): Promise<void> {
    const session = sessionById(sessionId);
    if (session.role !== "master") throw new Error("从站模拟会话不支持原始调试");
    if (session.status !== "connected") throw new Error("会话未连接，请先启动链路");
    if (session.polling) throw new Error("请先停止轮询后再进入调试模式");
    if (debugSessionId) throw new Error("调试模式已开启");

    debugSessionId = sessionId;
    debugHeartbeat = 0;
    emit("debug:state", { sessionId, active: true });
    debugTimer = setInterval(() => {
      if (!debugSessionId) return;
      debugHeartbeat += 1;
      const text = `DEVICE READY ${debugHeartbeat.toString().padStart(4, "0")}\r\n`;
      const data = Array.from(new TextEncoder().encode(text));
      emitDebug(debugSessionId, "rx", data);
      session.stats.rx += 1;
      emit("session:status", statusPayload(session));
    }, 1600);
  }

  async function stopDebug(sessionId: string): Promise<void> {
    if (!debugSessionId) return;
    if (debugSessionId !== sessionId) throw new Error("调试会话不匹配");
    stopDebugLoop(true);
  }

  async function sendDebug(sessionId: string, input: RawSendInput): Promise<number> {
    if (debugSessionId !== sessionId) throw new Error("调试模式未开启");
    const session = sessionById(sessionId);
    const payload = Array.from(
      encodeRawPayload(input.data, input.mode, {
        appendCr: input.appendCr,
        appendLf: input.appendLf,
      }),
    );
    emitDebug(sessionId, "tx", payload);
    session.stats.tx += 1;
    emit("session:status", statusPayload(session));
    setTimeout(() => {
      if (debugSessionId !== sessionId) return;
      emitDebug(sessionId, "rx", payload);
      session.stats.rx += 1;
      emit("session:status", statusPayload(session));
    }, 120);
    return payload.length;
  }

  async function startNetwork(sessionId: string, input: NetworkStartInput): Promise<NetworkState> {
    const serverMode = input.mode === "tcp-server" || input.mode === "udp-server";
    const relayMode = input.mode === "tcp-relay";
    if (serverMode && (input.localPort < 1 || input.localPort > 65535)) {
      throw new Error("监听端口需在 1–65535 之间");
    }
    if (!serverMode && !input.remoteHost?.trim()) {
      throw new Error("请输入远端主机地址");
    }
    if (!serverMode && (!input.remotePort || input.remotePort < 1)) {
      throw new Error("远端端口需在 1–65535 之间");
    }
    if (relayMode && (input.localPort < 1 || input.localPort > 65535)) {
      throw new Error("本地监听端口需在 1–65535 之间");
    }
    const localHost = input.localHost.trim() || "0.0.0.0";
    const endpoint = serverMode
      ? `${localHost}:${input.localPort}`
      : relayMode
        ? `${localHost}:${input.localPort} → ${input.remoteHost}:${input.remotePort}`
        : `${input.remoteHost}:${input.remotePort}`;
    const state: NetworkState = {
      sessionId,
      active: true,
      mode: input.mode,
      endpoint,
      clients: 1,
    };
    demoNetworks.set(sessionId, state);
    emit("network:state", state);
    return state;
  }

  async function stopNetwork(sessionId: string): Promise<void> {
    const timer = networkEchoTimers.get(sessionId);
    if (timer) {
      clearTimeout(timer);
      networkEchoTimers.delete(sessionId);
    }
    const previous = demoNetworks.get(sessionId);
    const state: NetworkState = {
      sessionId,
      active: false,
      mode: previous?.mode ?? null,
      endpoint: previous?.endpoint ?? null,
      clients: 0,
    };
    demoNetworks.set(sessionId, state);
    emit("network:state", state);
  }

  async function sendNetwork(sessionId: string, input: RawSendInput): Promise<number> {
    const state = demoNetworks.get(sessionId);
    if (!state?.active) throw new Error("网络助手尚未启动");
    const payload = Array.from(
      encodeRawPayload(input.data, input.mode, {
        appendCr: input.appendCr,
        appendLf: input.appendLf,
      }),
    );
    emit("network:data", {
      sessionId,
      direction: "tx",
      data: payload,
      connection: state.endpoint ?? "demo",
      timestamp: Date.now(),
    });
    const previous = networkEchoTimers.get(sessionId);
    if (previous) clearTimeout(previous);
    networkEchoTimers.set(
      sessionId,
      setTimeout(() => {
        emit("network:data", {
          sessionId,
          direction: "rx",
          data: payload,
          connection: state.endpoint ?? "demo",
          timestamp: Date.now(),
        });
        networkEchoTimers.delete(sessionId);
      }, 180),
    );
    return payload.length;
  }

  async function writeCustom(
    sessionId: string,
    definitionId: string | null,
    input: CustomWriteInput,
  ): Promise<void> {
    const session = sessionById(sessionId);
    const definition = definitionId
      ? session.definitions.find((candidate) => candidate.id === definitionId)
      : undefined;
    if (input.slaveId < 1 || input.slaveId > 247) {
      throw new Error("从站 ID 需在 1–247 之间");
    }
    if (definition && input.slaveId !== definition.slaveId) {
      throw new Error("Modbus 异常 0x0B：网关无法连接目标从站");
    }
    const rawValues = input.values.map((value) => value.trim()).filter(Boolean);
    if (!rawValues.length) throw new Error("请输入写入值");

    const quantity = rawValues.length;
    if (quantity > 1 && input.address + quantity > 0x10000) {
      throw new Error("写入地址范围超出 65535");
    }
    const addressHigh = (input.address >> 8) & 0xff;
    const addressLow = input.address & 0xff;
    const quantityHigh = (quantity >> 8) & 0xff;
    const quantityLow = quantity & 0xff;
    const writes: Array<{ address: number; value: number; bit: boolean }> = [];
    let requestPdu: number[];
    let responsePdu: number[];
    let label: string;

    switch (input.functionCode) {
      case 5: {
        if (quantity !== 1) throw new Error("FC05 只能写入一个线圈");
        const on = parseDemoCoil(rawValues[0] ?? "0");
        requestPdu = [0x05, addressHigh, addressLow, on ? 0xff : 0x00, 0x00];
        responsePdu = requestPdu;
        writes.push({ address: input.address, value: on ? 1 : 0, bit: true });
        label = "FC05";
        break;
      }
      case 6: {
        if (quantity !== 1) throw new Error("FC06 只能写入一个寄存器");
        const value = parseDemoRegister(rawValues[0] ?? "0");
        requestPdu = [0x06, addressHigh, addressLow, (value >> 8) & 0xff, value & 0xff];
        responsePdu = requestPdu;
        writes.push({ address: input.address, value, bit: false });
        label = "FC06";
        break;
      }
      case 15: {
        if (quantity > 1968) throw new Error("FC0F 一次最多写入 1968 个线圈");
        const coils = rawValues.map(parseDemoCoil);
        const byteCount = Math.ceil(quantity / 8);
        const packed = Array.from({ length: byteCount }, () => 0);
        coils.forEach((on, index) => {
          if (on) packed[Math.floor(index / 8)] |= 1 << (index % 8);
        });
        requestPdu = [
          0x0f,
          addressHigh,
          addressLow,
          0x00,
          quantityHigh,
          quantityLow,
          byteCount,
          ...packed,
        ];
        responsePdu = [0x0f, addressHigh, addressLow, 0x00, quantityHigh, quantityLow];
        coils.forEach((on, index) => {
          writes.push({ address: input.address + index, value: on ? 1 : 0, bit: true });
        });
        label = "FC0F";
        break;
      }
      case 16: {
        if (quantity > 123) throw new Error("FC10 一次最多写入 123 个寄存器");
        const registers = rawValues.map(parseDemoRegister);
        requestPdu = [
          0x10,
          addressHigh,
          addressLow,
          0x00,
          quantityHigh,
          quantityLow,
          quantity * 2,
          ...wordsToDataBytes(registers),
        ];
        responsePdu = [0x10, addressHigh, addressLow, 0x00, quantityHigh, quantityLow];
        registers.forEach((value, index) => {
          writes.push({ address: input.address + index, value, bit: false });
        });
        label = "FC10";
        break;
      }
      default:
        throw new Error("写入功能码仅支持 FC05 / FC06 / FC0F / FC10");
    }

    const transactionId = nextTransaction(session.id);
    const requestRaw =
      session.framing === "mbap"
        ? mbapFrame(transactionId, input.slaveId, requestPdu)
        : rtuFrame(input.slaveId, requestPdu);
    const responseRaw =
      session.framing === "mbap"
        ? mbapFrame(transactionId, input.slaveId, responsePdu)
        : rtuFrame(input.slaveId, responsePdu);
    const frames: Frame[] = [
      makeFrame(
        session,
        "tx",
        requestRaw,
        `${label} · 从站 ${input.slaveId} · 写入 ${input.address} × ${quantity}`,
      ),
      makeFrame(session, "rx", responseRaw, `${label} · 写入确认`, 2 + Math.random() * 4),
    ];
    session.stats.tx += 1;
    session.stats.rx += 1;
    emit("session:frames", { sessionId, frames });
    emit("session:status", statusPayload(session));

    if (!definition) return;
    const key = snapshotKey(sessionId, definition.id);
    const snapshot = latestSnapshots.get(key);
    if (!snapshot) return;
    const next = {
      ...snapshot,
      timestamp: Date.now(),
      error: undefined,
      values: snapshot.values.map((entry) => {
        const written = writes.find((item) => item.address === entry.address);
        if (!written) return entry;
        return {
          ...entry,
          words: [written.value],
          formatted: written.bit ? (written.value ? "ON" : "OFF") : formatNumber(written.value),
          numeric: written.value,
          stale: false,
          error: undefined,
        };
      }),
    };
    storeSnapshot(next);
    emit("session:data", next);
  }

  const demoFileTree: Record<string, FileServerEntry[]> = {
    "": [
      {
        name: "firmware",
        path: "firmware",
        isDir: true,
        size: 0,
        modifiedMs: Date.now() - 7_200_000,
      },
      {
        name: "logs",
        path: "logs",
        isDir: true,
        size: 0,
        modifiedMs: Date.now() - 3_600_000,
      },
      {
        name: "notes.txt",
        path: "notes.txt",
        isDir: false,
        size: 1_824,
        modifiedMs: Date.now() - 900_000,
      },
    ],
    firmware: [
      {
        name: "firmware.bin",
        path: "firmware/firmware.bin",
        isDir: false,
        size: 2_457_600,
        modifiedMs: Date.now() - 3_600_000,
      },
      {
        name: "release.txt",
        path: "firmware/release.txt",
        isDir: false,
        size: 512,
        modifiedMs: Date.now() - 5_400_000,
      },
    ],
    logs: [
      {
        name: "session.log",
        path: "logs/session.log",
        isDir: false,
        size: 28_672,
        modifiedMs: Date.now() - 120_000,
      },
    ],
  };

  let demoFileServer: FileServerStatus = {
    running: false,
    root: null,
    host: null,
    port: null,
    urls: [],
    startedAt: null,
    path: "",
    parent: null,
    uploads: 0,
    downloads: 0,
    entries: [],
    requests: [],
  };

  async function toolFileserverStart(input: FileServerStartInput): Promise<FileServerStatus> {
    await demoWait(240);
    if (!input.root.trim()) {
      throw { code: "invalidRoot", detail: "Select a folder to share" };
    }
    const host = input.host || "127.0.0.1";
    const port = input.port || 80;
    const urls =
      host === "0.0.0.0"
        ? [`http://127.0.0.1:${port}`, `http://192.168.1.10:${port}`]
        : [`http://${host}:${port}`];
    demoFileServer = {
      running: true,
      root: input.root,
      host,
      port,
      urls,
      startedAt: Date.now(),
      path: "",
      parent: null,
      uploads: 2,
      downloads: 5,
      entries: clone(demoFileTree[""] ?? []),
      requests: [
        {
          timestampMs: Date.now() - 42_000,
          remote: "192.168.1.24",
          method: "GET",
          path: "/download/firmware/firmware.bin",
          status: 200,
          bytes: 2_457_600,
        },
        {
          timestampMs: Date.now() - 120_000,
          remote: "192.168.1.31",
          method: "POST",
          path: "/upload",
          status: 303,
          bytes: 18_432,
        },
      ],
    };
    return clone(demoFileServer);
  }

  async function toolFileserverStop(): Promise<FileServerStatus> {
    await demoWait(180);
    demoFileServer = {
      ...demoFileServer,
      running: false,
      urls: [],
      path: "",
      parent: null,
      entries: [],
    };
    return clone(demoFileServer);
  }

  async function toolFileserverStatus(path = ""): Promise<FileServerStatus> {
    await demoWait(60);
    if (!demoFileServer.running) return clone(demoFileServer);
    const normalized = path.replace(/^\/+|\/+$/g, "");
    const entries = demoFileTree[normalized];
    if (!entries) {
      throw { code: "invalidPath", detail: "Folder does not exist" };
    }
    const segments = normalized ? normalized.split("/") : [];
    return {
      ...clone(demoFileServer),
      path: normalized,
      parent: normalized ? segments.slice(0, -1).join("/") : null,
      entries: clone(entries),
    };
  }

  const mqttTimers = new Map<string, ReturnType<typeof setInterval>>();

  async function toolMqttStart(input: MqttBrokerInput): Promise<void> {
    await demoWait(160);
    if (!input.host.trim()) {
      throw { code: "invalidHost", detail: "Broker host is required" };
    }
    if (mqttTimers.has(input.brokerId)) {
      throw { code: "brokerAlreadyRunning", detail: "This broker is already connected" };
    }
    emit("mqtt:state", {
      brokerId: input.brokerId,
      status: "connecting",
      detail: null,
      timestampMs: Date.now(),
    });
    let step = 0;
    let connected = false;
    const timer = setInterval(() => {
      step += 1;
      if (!connected) {
        connected = true;
        emit("mqtt:state", {
          brokerId: input.brokerId,
          status: "connected",
          detail: null,
          timestampMs: Date.now(),
        });
        return;
      }
      if (step % 3 === 0) {
        const payload = JSON.stringify({ demo: true, seq: step, value: 20 + Math.random() * 6 });
        emit("mqtt:message", {
          brokerId: input.brokerId,
          topic: "demo/telemetry",
          payloadText: payload,
          payloadHex: Array.from(new TextEncoder().encode(payload))
            .map((byte) => byte.toString(16).padStart(2, "0").toUpperCase())
            .join(" "),
          payloadBytes: new TextEncoder().encode(payload).length,
          qos: 0,
          retain: false,
          timestampMs: Date.now(),
        });
      }
    }, 700);
    mqttTimers.set(input.brokerId, timer);
  }

  async function toolMqttStop(brokerId: string): Promise<boolean> {
    await demoWait(120);
    const timer = mqttTimers.get(brokerId);
    if (!timer) return false;
    clearInterval(timer);
    mqttTimers.delete(brokerId);
    emit("mqtt:state", {
      brokerId,
      status: "disconnected",
      detail: null,
      timestampMs: Date.now(),
    });
    return true;
  }

  async function toolMqttPublish(input: MqttPublishInput): Promise<void> {
    await demoWait(80);
    if (!mqttTimers.has(input.brokerId)) {
      throw { code: "brokerNotRunning", detail: "Broker is not connected" };
    }
    if (!input.topic.trim()) {
      throw { code: "invalidTopic", detail: "Topic is required" };
    }
  }

  async function toolMqttSubscribe(input: MqttSubscribeInput): Promise<void> {
    await demoWait(80);
    if (!mqttTimers.has(input.brokerId)) {
      throw { code: "brokerNotRunning", detail: "Broker is not connected" };
    }
    if (!input.topic.trim()) {
      throw { code: "invalidTopic", detail: "Topic filter is required" };
    }
  }

  async function toolMqttUnsubscribe(_brokerId: string, _topic: string): Promise<void> {
    await demoWait(60);
  }

  async function toolPublicIp(): Promise<PublicIpInfo> {
    await demoWait(380);
    return {
      ip: "203.0.113.42",
      city: "Shanghai",
      region: "Shanghai",
      country: "China",
      countryCode: "CN",
      org: "Demo ISP",
      asn: "AS64500",
      isp: "Demo ISP",
      timezone: "Asia/Shanghai",
      latitude: 31.2304,
      longitude: 121.4737,
      provider: "demo",
    };
  }

  async function toolSshExecute(input: SshInput): Promise<SshResult> {
    await demoWait(520);
    if (!input.host.trim() || !input.username.trim()) {
      throw { code: "invalidHost", detail: "Host and username are required" };
    }
    return {
      host: input.host.trim(),
      port: input.port,
      username: input.username.trim(),
      authenticated: true,
      exitStatus: 0,
      stdout: `[demo] ${input.username}@${input.host}
$ ${input.command}
connected
`,
      stderr: "",
      elapsedMs: 312,
      truncated: false,
    };
  }

  async function toolLanDiscovery(_input: DiscoveryInput): Promise<DiscoveryResult> {
    await demoWait(900);
    return {
      elapsedMs: 890,
      devices: [
        {
          name: "Living Room TV",
          host: "living-room.local",
          address: "192.168.1.21",
          port: 8009,
          service: "_googlecast._tcp.local",
          source: "mdns",
          manufacturer: "Demo",
          model: "Cast",
          detail: "3 TXT",
        },
        {
          name: "Office Printer",
          host: "192.168.1.40",
          address: "192.168.1.40",
          service: "urn:schemas-upnp-org:device:Printer:1",
          source: "upnp",
          location: "http://192.168.1.40:49152/description.xml",
          manufacturer: "Demo",
          model: "Laser 100",
        },
      ],
    };
  }

  async function toolSpeedtestRun(input: SpeedTestInput): Promise<SpeedTestResult> {
    await demoWait(1400);
    return {
      server: "demo",
      downloadMbps: 92.4,
      uploadMbps: 23.8,
      latencyMs: 12.6,
      jitterMs: 1.8,
      downloadBytes: input.downloadBytes,
      uploadBytes: input.uploadBytes,
      elapsedMs: 1380,
    };
  }

  async function toolSslCert(input: SslCertInput): Promise<SslCertResult> {
    await demoWait(420);
    return {
      host: input.host,
      port: input.port,
      serverName: input.serverName || input.host,
      tlsVersion: "TLSv1_3",
      cipherSuite: "TLS13_AES_256_GCM_SHA384",
      elapsedMs: 380,
      chain: [
        {
          subject: "CN=demo.example.com",
          issuer: "CN=Demo Intermediate CA",
          serial: "01:02:03:04",
          notBefore: "2025-01-01T00:00:00Z",
          notAfter: "2027-01-01T00:00:00Z",
          daysRemaining: 400,
          expired: false,
          san: ["demo.example.com", "www.demo.example.com"],
          signatureAlgorithm: "1.2.840.113549.1.1.11",
          publicKeyAlgorithm: "1.2.840.10045.2.1",
          isCa: false,
          selfSigned: false,
        },
      ],
    };
  }

  async function toolSnmpQuery(input: SnmpInput): Promise<SnmpResult> {
    await demoWait(360);
    return {
      operation: input.operation,
      version: input.version,
      elapsedMs: 310,
      variables: input.oids.map((oid) => ({
        oid,
        valueType: "OctetString",
        value: oid.endsWith(".1.0") ? "Demo SNMP agent" : "demo-value",
      })),
    };
  }

  async function toolTextConvert(input: TextConvertInput): Promise<TextConvertResult> {
    await demoWait(80);
    const source =
      input.inputMode === "hex"
        ? new TextDecoder("utf-8").decode(
            Uint8Array.from(
              input.text
                .replace(/\s+/g, "")
                .match(/.{2}/g)
                ?.map((pair) => Number.parseInt(pair, 16)) ?? [],
            ),
          )
        : input.text;
    const bytes = new TextEncoder().encode(source);
    return {
      text: source,
      hex: Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0"))
        .join("")
        .toUpperCase(),
      bytes: bytes.length,
      encoding: input.toEncoding,
      lossy: false,
    };
  }

  async function toolFsList(input: FsListInput): Promise<FsListResult> {
    await demoWait(220);
    return {
      path: input.path,
      truncated: false,
      entries: ["app.log", "device.log", "notes.txt"].map((name, index) => ({
        name,
        path: `${input.path}/${name}`,
        isDir: false,
        size: 1024 * (index + 1),
        modifiedMs: Date.now() - index * 3_600_000,
      })),
    };
  }

  async function toolFsRename(input: RenameInput): Promise<RenameResult> {
    await demoWait(160);
    return {
      applied: !input.dryRun,
      renamed: input.dryRun ? 0 : input.pairs.length,
      failed: 0,
      items: input.pairs.map((pair) => ({
        from: pair.from,
        to: pair.to,
        status: "ok" as const,
      })),
    };
  }

  async function toolPortList(input: PortListInput): Promise<PortListResult> {
    await demoWait(260);
    const entries = [
      {
        protocol: "TCP",
        localAddr: "0.0.0.0",
        localPort: 80,
        state: "listen",
        pid: 4,
        process: "System",
      },
      {
        protocol: "TCP",
        localAddr: "127.0.0.1",
        localPort: 5173,
        state: "listen",
        pid: 8420,
        process: "node.exe",
      },
      {
        protocol: "UDP",
        localAddr: "0.0.0.0",
        localPort: 5353,
        state: "bound",
        pid: 1200,
        process: "svchost.exe",
      },
    ].filter((entry) => {
      if (input.listeningOnly && entry.state !== "listen" && entry.state !== "bound") return false;
      if (!input.filter) return true;
      return `${entry.process} ${entry.localPort}`
        .toLowerCase()
        .includes(input.filter.toLowerCase());
    });
    return { entries, truncated: false };
  }

  function demoBase64(text: string): string {
    const bytes = new TextEncoder().encode(text);
    let binary = "";
    for (const byte of bytes) binary += String.fromCharCode(byte);
    return btoa(binary);
  }

  function demoSshEmitOutput(sessionId: string, text: string): void {
    const session = demoSshSessions.get(sessionId);
    if (!session) return;
    session.output += text;
    session.cursor += new TextEncoder().encode(text).length;
    emit("ssh:data", { sessionId, data: demoBase64(text), timestampMs: Date.now() });
  }

  function demoSshPrompt(sessionId: string): string {
    const session = demoSshSessions.get(sessionId);
    if (!session) return "$ ";
    return `\x1b[32m${session.state.username}@${session.state.host}\x1b[0m:\x1b[34m${session.cwd}\x1b[0m$ `;
  }

  function demoSshEmitCwd(sessionId: string): void {
    const session = demoSshSessions.get(sessionId);
    if (!session) return;
    emit("ssh:cwd", { sessionId, path: session.cwd, timestampMs: Date.now() });
  }

  function demoSshState(
    sessionId: string,
    status: SshSessionState["status"],
    detail?: string,
  ): void {
    const session = demoSshSessions.get(sessionId);
    if (!session) return;
    session.state = { ...session.state, status, detail, cwd: session.cwd };
    emit("ssh:state", session.state);
  }

  function demoResolvePath(base: string, target: string): string {
    if (!target) return base;
    const absolute = target.startsWith("/") ? target : `${base}/${target}`;
    const stack: string[] = [];
    for (const part of absolute.split("/")) {
      if (!part || part === ".") continue;
      if (part === "..") stack.pop();
      else stack.push(part);
    }
    return `/${stack.join("/")}`;
  }

  function demoDemoFiles(path: string): SshFileEntry[] {
    const now = Date.now();
    const file = (name: string, size: number): SshFileEntry => ({
      name,
      path: path === "/" ? `/${name}` : `${path}/${name}`,
      isDir: false,
      size,
      modifiedMs: now - size * 1000,
      permissions: "-rw-r--r--",
      isSymlink: false,
    });
    const dir = (name: string): SshFileEntry => ({
      name,
      path: path === "/" ? `/${name}` : `${path}/${name}`,
      isDir: true,
      size: 0,
      modifiedMs: now - 3_600_000,
      permissions: "drwxr-xr-x",
      isSymlink: false,
    });
    if (path === "/" || path === "")
      return [dir("bin"), dir("etc"), dir("home"), dir("tmp"), dir("var")];
    if (path === "/home") return [dir("user")];
    if (/^\/home\/[^/]+$/.test(path)) {
      return [
        dir("docs"),
        dir("downloads"),
        file("notes.txt", 1280),
        file("deploy.sh", 640),
        file("server.log", 5240),
      ];
    }
    if (/^\/home\/[^/]+\/docs$/.test(path))
      return [file("README.md", 2048), file("config.yaml", 512)];
    if (/^\/home\/[^/]+\/downloads$/.test(path))
      return [file("firmware.bin", 4096), file("driver.zip", 20480)];
    return [dir("empty")];
  }

  function demoSshRunCommand(sessionId: string, command: string): void {
    const session = demoSshSessions.get(sessionId);
    if (!session) return;
    const trimmed = command.trim();
    const [name, ...rest] = trimmed.split(/\s+/);
    demoSshEmitOutput(sessionId, "\r\n");
    if (!trimmed) {
      demoSshEmitOutput(sessionId, demoSshPrompt(sessionId));
      return;
    }
    if (name === "pwd") {
      demoSshEmitOutput(sessionId, `${session.cwd}\r\n`);
    } else if (name === "cd") {
      session.cwd = demoResolvePath(session.cwd, rest[0] ?? `/home/${session.state.username}`);
      demoSshEmitCwd(sessionId);
    } else if (name === "ls") {
      demoSshEmitOutput(
        sessionId,
        `${demoDemoFiles(session.cwd)
          .map((entry) => entry.name)
          .join("  ")}\r\n`,
      );
    } else if (name === "whoami") {
      demoSshEmitOutput(sessionId, `${session.state.username}\r\n`);
    } else if (name === "hostname") {
      demoSshEmitOutput(sessionId, `${session.state.host}\r\n`);
    } else if (name === "uname") {
      demoSshEmitOutput(sessionId, "Linux demo 6.8.0 x86_64 GNU/Linux\r\n");
    } else if (name === "echo") {
      demoSshEmitOutput(sessionId, `${rest.join(" ")}\r\n`);
    } else if (name === "help") {
      demoSshEmitOutput(
        sessionId,
        "demo commands: pwd, cd, ls, whoami, hostname, uname, echo, clear, exit\r\n",
      );
    } else if (name === "clear") {
      demoSshEmitOutput(sessionId, "\x1b[2J\x1b[H");
    } else if (name === "exit") {
      demoSshEmitOutput(sessionId, "logout\r\n");
      demoSshState(sessionId, "disconnected", "demo session closed");
      return;
    } else {
      demoSshEmitOutput(sessionId, `bash: ${name}: command not found\r\n`);
    }
    demoSshEmitOutput(sessionId, demoSshPrompt(sessionId));
  }

  async function toolSshConnect(input: SshConnectInput): Promise<SshSessionState> {
    await demoWait(420);
    if (!input.host.trim() || !input.username.trim()) {
      throw { code: "invalidHost", detail: "Host and username are required" };
    }
    const sessionId = `ssh-demo-${Date.now().toString(36)}`;
    const state: SshSessionState = {
      sessionId,
      name: input.name,
      host: input.host.trim(),
      port: input.port,
      username: input.username.trim(),
      status: "connected",
      cols: input.cols,
      rows: input.rows,
      connectedAtMs: Date.now(),
      cwd: `/home/${input.username.trim()}`,
    };
    demoSshSessions.set(sessionId, {
      state,
      cwd: `/home/${state.username}`,
      pending: "",
      cursor: 0,
      output: "",
    });
    emit("ssh:state", state);
    emit("ssh:cwd", { sessionId, path: `/home/${state.username}`, timestampMs: Date.now() });
    demoSshEmitOutput(
      sessionId,
      `Welcome to Modbus Tool demo SSH\r\n${state.username}@${state.host}\r\n`,
    );
    demoSshEmitOutput(sessionId, demoSshPrompt(sessionId));
    return state;
  }

  async function toolSshList(): Promise<SshSessionState[]> {
    return Array.from(demoSshSessions.values(), (session) => session.state);
  }

  async function toolSshWrite(sessionId: string, data: string): Promise<void> {
    const session = demoSshSessions.get(sessionId);
    if (!session) throw { code: "sshSessionMissing", detail: "SSH session is not connected" };
    if (data.includes("\r") || data.includes("\n")) {
      const [before] = data.split(/[\r\n]/, 1);
      const command = session.pending + before;
      session.pending = "";
      demoSshEmitOutput(sessionId, before);
      demoSshRunCommand(sessionId, command);
      return;
    }
    session.pending += data;
    demoSshEmitOutput(sessionId, data);
  }

  async function toolSshResize(sessionId: string, cols: number, rows: number): Promise<void> {
    const session = demoSshSessions.get(sessionId);
    if (session) session.state = { ...session.state, cols, rows };
  }

  async function toolSshDisconnect(sessionId: string): Promise<boolean> {
    const session = demoSshSessions.get(sessionId);
    if (!session) return false;
    demoSshState(sessionId, "disconnected", "disconnected by user");
    demoSshSessions.delete(sessionId);
    return true;
  }

  async function toolSshSftpList(sessionId: string, path?: string): Promise<SshListResult> {
    await demoWait(120);
    const session = demoSshSessions.get(sessionId);
    if (!session) throw { code: "sshSessionMissing", detail: "SSH session is not connected" };
    const resolved = path && path.trim() ? demoResolvePath(session.cwd, path) : session.cwd;
    return { path: resolved, entries: demoDemoFiles(resolved) };
  }

  async function toolSshSftpMkdir(_sessionId: string, _path: string): Promise<void> {
    await demoWait(100);
  }

  async function toolSshSftpRemove(
    _sessionId: string,
    _path: string,
    _isDir: boolean,
  ): Promise<void> {
    await demoWait(100);
  }

  async function toolSshSftpRename(_sessionId: string, _from: string, _to: string): Promise<void> {
    await demoWait(100);
  }

  async function toolSshSftpReadFile(sessionId: string, path: string): Promise<SshFileContent> {
    await demoWait(140);
    if (!demoSshSessions.has(sessionId)) {
      throw { code: "sshSessionMissing", detail: "SSH session is not connected" };
    }
    const text =
      demoSshFileContents.get(path) ??
      (path.endsWith(".json")
        ? '{"security":{"allow_anonymous":false,"users":[{"username":"admin","password":"change-me"}]}}\n'
        : path.endsWith(".yaml") || path.endsWith(".yml")
          ? "listen:\n  host: 0.0.0.0\n  port: 9001\nvariables:\n  - name: demo\n    value: 1\n"
          : "# demo config\nlistener 1883 0.0.0.0\nallow_anonymous false\n");
    const data = demoBytesToBase64(text);
    return { path, size: text.length, modifiedMs: Date.now(), data };
  }

  async function toolSshSftpWriteFile(input: SshWriteFileInput): Promise<SshWriteFileResult> {
    await demoWait(160);
    if (!demoSshSessions.has(input.sessionId)) {
      throw { code: "sshSessionMissing", detail: "SSH session is not connected" };
    }
    const text = demoBase64ToText(input.data);
    demoSshFileContents.set(input.path, text);
    return { path: input.path, bytes: text.length };
  }

  async function toolSshTransfer(
    sessionId: string,
    direction: "upload" | "download",
    path: string,
  ): Promise<void> {
    const total = 2_400_000;
    emit("ssh:transfer", {
      sessionId,
      direction,
      path,
      transferred: 0,
      total,
      status: "start",
      timestampMs: Date.now(),
    });
    for (const ratio of [0.25, 0.6, 1]) {
      await demoWait(320);
      emit("ssh:transfer", {
        sessionId,
        direction,
        path,
        transferred: Math.round(total * ratio),
        total,
        status: ratio === 1 ? "done" : "progress",
        timestampMs: Date.now(),
      });
    }
  }

  async function toolSshUpload(input: SshTransferInput): Promise<void> {
    await toolSshTransfer(input.sessionId, "upload", input.localPath);
  }

  async function toolSshDownload(input: SshDownloadInput): Promise<void> {
    await toolSshTransfer(input.sessionId, "download", input.remotePath);
  }

  async function toolSshSetCwdTracking(sessionId: string, enabled: boolean): Promise<void> {
    if (enabled) demoSshEmitCwd(sessionId);
  }

  async function toolSshReadOutput(sessionId: string, cursor?: number): Promise<SshReadResult> {
    const session = demoSshSessions.get(sessionId);
    if (!session) throw { code: "sshSessionMissing", detail: "SSH session is not connected" };
    const start = cursor ?? 0;
    return {
      sessionId,
      data: start === 0 ? session.output : "",
      cursor: session.cursor,
      truncated: false,
    };
  }

  async function toolSshMcpTools(): Promise<McpToolDescriptor[]> {
    return [
      {
        name: "ssh_list",
        description: "List live SSH sessions.",
        inputSchema: { type: "object", properties: {} },
      },
      {
        name: "ssh_send",
        description: "Send input to an SSH session.",
        inputSchema: {
          type: "object",
          properties: { sessionId: { type: "string" }, data: { type: "string" } },
          required: ["sessionId", "data"],
        },
      },
    ];
  }

  async function toolSshMcpCall(name: string, args: Record<string, unknown>): Promise<unknown> {
    let result: unknown;
    if (name === "ssh_list") result = await toolSshList();
    else if (name === "ssh_send") {
      await toolSshWrite(String(args.sessionId ?? ""), String(args.data ?? ""));
      result = { sent: String(args.data ?? "").length };
    } else throw { code: "mcpUnknownTool", detail: `Unknown SSH MCP tool: ${name}` };
    return {
      content: [{ type: "text", text: JSON.stringify(result) }],
      isError: false,
    };
  }

  async function pickSavePath(suggestedName: string): Promise<string | null> {
    return `demo-${suggestedName}`;
  }

  function demoDbDatabases(engine: "mysql" | "sqlite"): DbDatabase[] {
    if (engine === "sqlite") return [{ name: "main" }];
    return [
      { name: "shop" },
      { name: "analytics" },
      ...demoDbExtraDatabases.map((name) => ({ name })),
      { name: "information_schema" },
    ];
  }

  function demoDbTables(database: string): DbTable[] {
    if (database === "analytics") {
      return [
        { name: "events", kind: "table" },
        { name: "daily_stats", kind: "table" },
        { name: "event_summary", kind: "view" },
      ];
    }
    if (database === "information_schema") {
      return [
        { name: "TABLES", kind: "view" },
        { name: "COLUMNS", kind: "view" },
      ];
    }
    return [
      { name: "users", kind: "table" },
      { name: "orders", kind: "table" },
      { name: "products", kind: "table" },
      { name: "order_summary", kind: "view" },
    ];
  }

  function demoDbCell(text: string | null, kind: string): DbCell {
    return { text, kind };
  }

  function demoDbResult(limit: number, offset: number): DbQueryResult {
    const total = 253;
    const names = ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel"];
    const rows: DbCell[][] = [];
    for (let index = offset; index < Math.min(total, offset + limit); index += 1) {
      const id = index + 1;
      rows.push([
        demoDbCell(String(id), "int"),
        demoDbCell(`${names[index % names.length]} 设备 ${id}`, "text"),
        demoDbCell((12.5 + (index % 17) * 3.25).toFixed(2), "decimal"),
        demoDbCell(index % 3 === 0 ? "0" : "1", "int"),
        demoDbCell(
          `2026-0${(index % 9) + 1}-${String((index % 27) + 1).padStart(2, "0")} 10:${String(
            index % 60,
          ).padStart(2, "0")}:00`,
          "datetime",
        ),
        demoDbCell(index % 4 === 0 ? null : `备注 ${id}`, index % 4 === 0 ? "null" : "text"),
        demoDbCell(index % 5 === 0 ? "DEADBEEF00FF" : "4142434445", "bytes"),
        demoDbCell(
          index % 2 === 0 ? '{"region":"east","online":true}' : null,
          index % 2 === 0 ? "json" : "null",
        ),
      ]);
    }
    return {
      columns: [
        { name: "id", dataType: "bigint" },
        { name: "name", dataType: "varchar(128)" },
        { name: "price", dataType: "decimal(10,2)" },
        { name: "active", dataType: "tinyint" },
        { name: "created_at", dataType: "datetime" },
        { name: "note", dataType: "text" },
        { name: "payload", dataType: "blob" },
        { name: "meta", dataType: "json" },
      ],
      rows,
      rowsAffected: 0,
      elapsedMs: 4.2,
      truncated: offset + rows.length < total,
      statementKind: "select",
      totalRows: total,
    };
  }

  async function toolDbConnect(input: DbConnectInput): Promise<DbConnectionState> {
    await demoWait(360);
    if (input.engine === "mysql" && (!input.host.trim() || !input.username.trim())) {
      throw { code: "invalidHost", detail: "MySQL host and username are required" };
    }
    if (input.engine === "sqlite" && !input.filePath.trim()) {
      throw { code: "invalidPath", detail: "SQLite file path is required" };
    }
    const sessionId = `db-demo-${Date.now().toString(36)}`;
    const state: DbConnectionState = {
      sessionId,
      name:
        input.name?.trim() ||
        (input.engine === "mysql"
          ? `${input.username}@${input.host}`
          : input.filePath.split(/[\\/]/).pop() || "demo.sqlite"),
      engine: input.engine,
      host: input.engine === "mysql" ? input.host : undefined,
      port: input.engine === "mysql" ? input.port : undefined,
      database: input.engine === "mysql" ? input.database || "shop" : "main",
      filePath: input.engine === "sqlite" ? input.filePath : undefined,
      serverVersion: input.engine === "mysql" ? "8.4.0-demo" : "3.46.0",
      status: "connected",
      connectedAtMs: Date.now(),
    };
    demoDbSessions.set(sessionId, {
      state,
      engine: input.engine,
      database: state.database ?? "main",
    });
    return state;
  }

  async function toolDbList(): Promise<DbConnectionState[]> {
    return Array.from(demoDbSessions.values(), (session) => session.state);
  }

  async function toolDbDisconnect(sessionId: string): Promise<boolean> {
    return demoDbSessions.delete(sessionId);
  }

  async function toolDbDatabases(sessionId: string): Promise<DbDatabase[]> {
    await demoWait(80);
    const session = demoDbSessions.get(sessionId);
    if (!session) throw { code: "dbSessionMissing", detail: "Database session is not connected" };
    return demoDbDatabases(session.engine);
  }

  async function toolDbTables(sessionId: string, database?: string): Promise<DbTable[]> {
    await demoWait(80);
    const session = demoDbSessions.get(sessionId);
    if (!session) throw { code: "dbSessionMissing", detail: "Database session is not connected" };
    return demoDbTables(database || session.database);
  }

  async function toolDbQuery(input: DbQueryInput): Promise<DbQueryResult> {
    await demoWait(180);
    if (!demoDbSessions.has(input.sessionId)) {
      throw { code: "dbSessionMissing", detail: "Database session is not connected" };
    }
    const first = input.sql.trim().split(/\s+/, 1)[0]?.toLowerCase() ?? "";
    if (["insert", "update", "delete", "create", "drop", "alter", "truncate"].includes(first)) {
      return {
        columns: [],
        rows: [],
        rowsAffected: first === "delete" ? 3 : 1,
        lastInsertId: first === "insert" ? 54 : undefined,
        elapsedMs: 2.1,
        truncated: false,
        statementKind: "write",
      };
    }
    if (first === "show" || input.sql.toLowerCase().includes("tables")) {
      const session = demoDbSessions.get(input.sessionId);
      const tables = demoDbTables(input.database || session?.database || "shop");
      return {
        columns: [{ name: "Tables_in_demo", dataType: "varchar" }],
        rows: tables.map((table) => [demoDbCell(table.name, "text")]),
        rowsAffected: 0,
        elapsedMs: 1.2,
        truncated: false,
        statementKind: "select",
      };
    }
    return demoDbResult(input.maxRows, 0);
  }

  async function toolDbTableData(input: DbTableDataInput): Promise<DbQueryResult> {
    await demoWait(140);
    if (!demoDbSessions.has(input.sessionId)) {
      throw { code: "dbSessionMissing", detail: "Database session is not connected" };
    }
    return demoDbResult(input.limit, input.offset);
  }

  async function toolDbTableMeta(
    _sessionId: string,
    database: string | undefined,
    table: string,
  ): Promise<DbTableMeta> {
    await demoWait(80);
    return {
      database,
      table,
      columns: [
        { name: "id", dataType: "bigint", nullable: false, primaryKey: true },
        { name: "name", dataType: "varchar(128)", nullable: false, primaryKey: false },
        { name: "price", dataType: "decimal(10,2)", nullable: true, primaryKey: false },
        { name: "active", dataType: "tinyint", nullable: true, primaryKey: false },
        { name: "created_at", dataType: "datetime", nullable: true, primaryKey: false },
        { name: "note", dataType: "text", nullable: true, primaryKey: false },
        { name: "payload", dataType: "blob", nullable: true, primaryKey: false },
        { name: "meta", dataType: "json", nullable: true, primaryKey: false },
      ],
      primaryKeys: ["id"],
    };
  }

  async function toolDbUpdateRow(input: DbUpdateRowInput): Promise<DbUpdateRowResult> {
    await demoWait(160);
    if (!input.primaryKeys.length) {
      throw { code: "dbNoPrimaryKey", detail: "This table has no primary key" };
    }
    return { rowsAffected: 1, elapsedMs: 12.4 };
  }

  async function toolDbInsertRow(input: DbInsertRowInput): Promise<DbInsertRowResult> {
    await demoWait(140);
    if (!input.table.trim()) throw { code: "dbQuery", detail: "Table name is required" };
    return { rowsAffected: 1, lastInsertId: 254, elapsedMs: 9.8 };
  }

  async function toolDbDeleteRow(input: DbDeleteRowInput): Promise<DbUpdateRowResult> {
    await demoWait(140);
    if (!input.primaryKeys.length) {
      throw { code: "dbNoPrimaryKey", detail: "This table has no primary key" };
    }
    return { rowsAffected: 1, elapsedMs: 8.2 };
  }

  async function toolDbCreateDatabase(input: DbCreateDatabaseInput): Promise<void> {
    await demoWait(180);
    const name = input.name.trim();
    if (!name) throw { code: "dbEmptyName", detail: "Database name is required" };
    if (demoDbExtraDatabases.includes(name)) {
      throw { code: "dbCreateDatabase", detail: `Database '${name}' already exists` };
    }
    demoDbExtraDatabases.push(name);
  }

  async function toolDbCompareStructure(input: DbCompareInput): Promise<DbStructureCompareResult> {
    await demoWait(520);
    return {
      source: input.sourceDatabase || "shop",
      target: input.targetDatabase || "analytics",
      summary: { same: 1, changed: 1, missingSource: 1, missingTarget: 1 },
      tables: [
        {
          table: "users",
          status: "changed",
          source: [
            { name: "id", dataType: "bigint", nullable: false, primaryKey: true },
            { name: "name", dataType: "varchar(128)", nullable: false, primaryKey: false },
            { name: "email", dataType: "varchar(255)", nullable: true, primaryKey: false },
          ],
          target: [
            { name: "id", dataType: "bigint", nullable: false, primaryKey: true },
            { name: "name", dataType: "varchar(128)", nullable: false, primaryKey: false },
            { name: "email", dataType: "text", nullable: true, primaryKey: false },
            { name: "created_at", dataType: "datetime", nullable: true, primaryKey: false },
          ],
          changes: ["email: type varchar(255) -> text", "created_at: only in target"],
        },
        {
          table: "orders",
          status: "same",
          source: [
            { name: "id", dataType: "bigint", nullable: false, primaryKey: true },
            { name: "amount", dataType: "decimal(10,2)", nullable: true, primaryKey: false },
          ],
          target: [
            { name: "id", dataType: "bigint", nullable: false, primaryKey: true },
            { name: "amount", dataType: "decimal(10,2)", nullable: true, primaryKey: false },
          ],
          changes: [],
        },
        {
          table: "products",
          status: "missingTarget",
          source: [
            { name: "id", dataType: "bigint", nullable: false, primaryKey: true },
            { name: "title", dataType: "varchar(128)", nullable: false, primaryKey: false },
          ],
          target: undefined,
          changes: [],
        },
        {
          table: "events",
          status: "missingSource",
          source: undefined,
          target: [
            { name: "id", dataType: "bigint", nullable: false, primaryKey: true },
            { name: "payload", dataType: "json", nullable: true, primaryKey: false },
          ],
          changes: [],
        },
      ],
    };
  }

  async function toolDbCompareData(input: DbDataCompareInput): Promise<DbDataCompareResult> {
    await demoWait(620);
    const cell = (text: string | null, kind: string) => ({ text, kind });
    return {
      sourceTable: input.sourceTable,
      targetTable: input.targetTable,
      columns: ["id", "name", "price", "note"],
      primaryKeys: ["id"],
      summary: { same: 251, changed: 1, missingSource: 1, missingTarget: 1 },
      truncated: false,
      rows: [
        {
          key: "2",
          status: "changed",
          source: [
            cell("2", "int"),
            cell("Bravo 设备 2", "text"),
            cell("15.75", "decimal"),
            cell(null, "null"),
          ],
          target: [
            cell("2", "int"),
            cell("Bravo 设备 2", "text"),
            cell("18.00", "decimal"),
            cell("价格调整", "text"),
          ],
          changes: [
            { column: "price", source: cell("15.75", "decimal"), target: cell("18.00", "decimal") },
            { column: "note", source: cell(null, "null"), target: cell("价格调整", "text") },
          ],
        },
        {
          key: "54",
          status: "added",
          source: undefined,
          target: [
            cell("54", "int"),
            cell("新增设备", "text"),
            cell("99.00", "decimal"),
            cell("target only", "text"),
          ],
          changes: [],
        },
        {
          key: "53",
          status: "removed",
          source: [
            cell("53", "int"),
            cell("旧设备", "text"),
            cell("12.00", "decimal"),
            cell("source only", "text"),
          ],
          target: undefined,
          changes: [],
        },
      ],
    };
  }

  async function toolDbExportSql(input: DbExportInput): Promise<DbExportResult> {
    await demoWait(420);
    return {
      filePath: input.filePath,
      tables: input.tables.length ? input.tables : ["users", "orders", "products"],
      rows: 253,
      bytes: 48_420,
      elapsedMs: 410,
    };
  }

  async function toolDbImportSql(_input: DbImportInput): Promise<DbImportResult> {
    await demoWait(480);
    return { executed: 12, failed: 0, errors: [], elapsedMs: 460 };
  }

  const demoSecrets = new Map<string, string>();

  async function secretSave(key: string, value: string): Promise<void> {
    demoSecrets.set(key, value);
  }

  async function secretLoad(key: string): Promise<string | null> {
    return demoSecrets.get(key) ?? null;
  }

  async function secretDelete(key: string): Promise<void> {
    demoSecrets.delete(key);
  }

  function escapeDemoHtml(value: string): string {
    return value
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;");
  }

  async function toolMdPdfPreview(input: MdPdfInput): Promise<string> {
    await demoWait(120);
    return `<!DOCTYPE html><html lang="zh-CN"><head><meta charset="utf-8" /><title>${escapeDemoHtml(input.title)}</title><style>body{margin:0;padding:32px;font-family:"Microsoft YaHei","Segoe UI",sans-serif;color:#24292f;line-height:1.6}h1{color:#101c33}pre{white-space:pre-wrap;font-family:Consolas,monospace;font-size:12px;background:#f8fafc;border:1px solid #e2e8f0;border-left:3px solid #1668dc;padding:16px;border-radius:6px}</style></head><body><h1>${escapeDemoHtml(input.title || "Document")}</h1><p>浏览器演示模式仅显示 Markdown 源文；桌面版会渲染完整样式并导出 PDF。</p><pre>${escapeDemoHtml(input.markdown)}</pre></body></html>`;
  }

  async function toolMdPdf(_input: MdPdfInput, _path: string): Promise<MdPdfResult> {
    throw new Error("PDF export requires the desktop application");
  }

  async function saveBase64File(path: string, data: string): Promise<void> {
    const anchor = document.createElement("a");
    anchor.href = data.startsWith("data:") ? data : `data:application/octet-stream;base64,${data}`;
    anchor.download = path.split(/[\\/]/).pop() || "download.bin";
    anchor.click();
  }

  async function toolScreenshotCapture(): Promise<ScreenshotCapture> {
    throw new Error("Screen capture requires the desktop application");
  }

  async function toolScreenshotCopy(_dataUrl: string): Promise<void> {
    throw new Error("Screen capture requires the desktop application");
  }

  async function toolDiffCompare(_input: DiffCompareInput): Promise<DiffCompareResult> {
    throw new Error("File comparison requires the desktop application");
  }

  async function toolDiffCreatePatch(_input: DiffPatchCreateInput): Promise<DiffPatchCreateResult> {
    throw new Error("Patch creation requires the desktop application");
  }

  async function toolDiffApplyPatch(_input: DiffPatchApplyInput): Promise<DiffPatchApplyResult> {
    throw new Error("Patch application requires the desktop application");
  }

  // --- Automation task system (browser demo) --------------------------------
  const demoPackages = new Map<string, PackageSource>();
  const demoTasks: TaskGroup[] = [];
  const demoProjects: AutomationProject[] = [];
  const demoHistory: HistoryRecord[] = [];
  const demoRuns = new Map<string, RunInfo>();
  let demoRunSeq = 0;

  const seedSource: PackageSource = {
    info: {
      id: "demo-check",
      taskCode: "demo-check",
      name: "示例：系统检查",
      author: "demo",
      downloadUrl: "",
      taskType: "diagnostic",
      version: "v1.0",
      description: "浏览器演示任务：打印主机信息",
    },
    commands: [
      {
        name: "打印信息",
        taskFile: "check.yaml",
        description: "执行一条 echo 命令",
        params: [
          {
            name: "消息",
            code: "message",
            type: "string",
            default: "hello",
            required: false,
            description: "输出内容",
          },
        ],
      },
    ],
    files: {
      "check.yaml":
        'tasks:\n  - name: "系统信息"\n    steps:\n      - run: "echo \\"host=${.ssh_ip}\\""\n',
    },
    infoText: "浏览器演示任务",
    version: "v1.0",
  };
  demoPackages.set("demo-check/demo0001", seedSource);
  demoTasks.push({
    taskCode: "demo-check",
    name: seedSource.info.name,
    versions: [
      {
        id: "local-demo0001",
        taskCode: "demo-check",
        name: seedSource.info.name,
        author: "demo",
        downloadUrl: "",
        taskType: "diagnostic",
        md5: "demo0001",
        createdAt: Math.floor(Date.now() / 1000),
        version: "v1.0",
        status: "local_only",
        localVersion: "v1.0",
      },
    ],
  });

  async function automationTasksList(_serverUrl: string): Promise<TaskList> {
    return { groups: clone(demoTasks), remoteError: null };
  }

  async function automationTaskDownload(
    _serverUrl: string,
    taskCode: string,
    md5?: string | null,
  ): Promise<TaskSaved> {
    const source =
      demoPackages.get(`${taskCode}/${md5 ?? "demo0001"}`) ??
      demoPackages.get("demo-check/demo0001");
    if (!source) throw new Error("远端任务不存在");
    return {
      taskCode: source.info.taskCode,
      md5: md5 ?? "demo0001",
      version: source.info.version,
      name: source.info.name,
    };
  }

  async function automationTaskDeleteLocal(_taskCode: string, _md5: string): Promise<void> {
    return;
  }

  async function automationTaskImportZip(_zipPath: string): Promise<TaskSaved> {
    throw new Error("浏览器演示模式不支持导入 zip，请使用桌面应用");
  }

  async function automationTaskExportZip(
    _taskCode: string,
    _md5: string,
    _zipPath: string,
  ): Promise<void> {
    throw new Error("浏览器演示模式不支持导出 zip，请使用桌面应用");
  }

  async function automationTaskValidate(yaml: string): Promise<void> {
    let parsed: unknown;
    try {
      parsed = parseYaml(yaml);
    } catch (error) {
      throw new Error(`解析 YAML 失败: ${error instanceof Error ? error.message : String(error)}`, {
        cause: error,
      });
    }
    if (
      !parsed ||
      typeof parsed !== "object" ||
      !Array.isArray((parsed as { tasks?: unknown }).tasks)
    ) {
      throw new Error("task file contains no tasks");
    }
  }

  async function automationTaskLoadSource(taskCode: string, md5: string): Promise<PackageSource> {
    const source = demoPackages.get(`${taskCode}/${md5}`);
    if (!source) throw new Error("任务版本不存在");
    return clone(source);
  }

  async function automationTaskSave(source: PackageSource): Promise<TaskSaved> {
    const taskCode = source.info.taskCode.trim();
    const md5 = `demo${Date.now().toString(16).slice(-6)}`;
    demoPackages.set(`${taskCode}/${md5}`, clone(source));
    const existing = demoTasks.find((group) => group.taskCode === taskCode);
    const version = {
      id: `local-${md5}`,
      taskCode,
      name: source.info.name,
      author: source.info.author || "demo",
      downloadUrl: "",
      taskType: source.info.taskType || "custom",
      md5,
      createdAt: Math.floor(Date.now() / 1000),
      version: source.version || source.info.version || "v1.0",
      status: "local_only" as const,
      localVersion: source.version || source.info.version || "v1.0",
    };
    if (existing) existing.versions = [version, ...existing.versions];
    else demoTasks.push({ taskCode, name: source.info.name, versions: [version] });
    return { taskCode, md5, version: version.version, name: source.info.name };
  }

  async function automationAnnouncements(_serverUrl: string): Promise<unknown> {
    return {
      data: [
        {
          id: 1,
          title: "浏览器演示模式",
          content: "当前为纯前端演示，不会连接真实 SSH 主机。",
          published_at: new Date().toISOString(),
        },
      ],
    };
  }

  async function automationProjectsList(): Promise<AutomationProject[]> {
    return clone(demoProjects);
  }

  async function automationProjectCreate(
    input: AutomationProjectInput,
  ): Promise<AutomationProject> {
    const project: AutomationProject = {
      id: `demo-project-${Date.now().toString(36)}`,
      name: input.name,
      soft: input.soft,
      os: input.os,
      arch: input.arch,
      createdAtMs: Date.now(),
      hosts: input.hosts.map((host) => ({
        profileId: host.profileId,
        name: host.name,
        ip: host.ip,
        port: host.port,
        username: host.username,
        auth: host.auth,
        keyPath: host.keyPath ?? "",
        code: host.code,
      })),
    };
    demoProjects.unshift(project);
    return clone(project);
  }

  async function automationProjectUpdate(
    id: string,
    input: AutomationProjectInput,
  ): Promise<AutomationProject> {
    const index = demoProjects.findIndex((project) => project.id === id);
    if (index < 0) throw new Error("项目不存在");
    const project: AutomationProject = {
      ...demoProjects[index],
      name: input.name,
      soft: input.soft,
      os: input.os,
      arch: input.arch,
      hosts: input.hosts.map((host) => ({
        profileId: host.profileId,
        name: host.name,
        ip: host.ip,
        port: host.port,
        username: host.username,
        auth: host.auth,
        keyPath: host.keyPath ?? "",
        code: host.code,
      })),
    };
    demoProjects[index] = project;
    return clone(project);
  }

  async function automationProjectDelete(id: string): Promise<void> {
    const index = demoProjects.findIndex((project) => project.id === id);
    if (index >= 0) demoProjects.splice(index, 1);
  }

  async function automationHistoryList(
    projectId?: string | null,
    taskCode?: string | null,
    page = 1,
    size = 20,
  ): Promise<HistoryPage> {
    const filtered = demoHistory.filter(
      (record) =>
        (!projectId || record.projectId === projectId) &&
        (!taskCode || record.taskCode === taskCode),
    );
    const start = (page - 1) * size;
    return {
      data: clone(filtered.slice(start, start + size)),
      total: filtered.length,
      page,
      size,
    };
  }

  async function automationHistoryDetail(historyId: string): Promise<HistoryRecord> {
    const record = demoHistory.find((item) => item.historyId === historyId);
    if (!record) throw new Error("历史记录不存在");
    return clone(record);
  }

  async function automationHistoryDelete(historyId: string): Promise<void> {
    const index = demoHistory.findIndex((item) => item.historyId === historyId);
    if (index >= 0) demoHistory.splice(index, 1);
  }

  async function automationHistoryHostLogs(historyId: string): Promise<Record<string, string>> {
    const record = demoHistory.find((item) => item.historyId === historyId);
    if (!record) return {};
    return { "demo.log": record.outputLog };
  }

  async function automationHistoryExportPackage(
    _historyId: string,
    _zipPath: string,
  ): Promise<void> {
    throw new Error("浏览器演示模式不支持导出历史包，请使用桌面应用");
  }

  async function automationHistoryRetryUpload(
    _historyId: string,
    _serverUrl: string,
  ): Promise<void> {
    return;
  }

  async function automationHostAudit(
    historyId?: string | null,
    hostIp?: string | null,
  ): Promise<HostAuditRecord[]> {
    const records: HostAuditRecord[] = [];
    for (const record of demoHistory) {
      if (historyId && record.historyId !== historyId) continue;
      for (const host of record.result?.hosts ?? []) {
        if (hostIp && host.ip !== hostIp) continue;
        for (const task of host.tasks) {
          for (const step of task.steps ?? []) {
            records.push({
              id: records.length + 1,
              historyId: record.historyId,
              hostIp: host.ip,
              hostCode: host.code ?? "",
              taskName: task.name,
              stepIndex: step.index,
              stepLabel: step.label,
              status: step.status,
              reason: step.reason ?? "",
              stdoutTail: step.stdoutTail ?? "",
              error: step.error ?? "",
              timestampMs: record.finishedAtMs,
              logFile: host.logFile ?? "",
            });
          }
        }
      }
    }
    return records;
  }

  async function automationRun(input: RunTaskInput): Promise<RunInfo> {
    if (!input.hosts.length) throw new Error("没有选择任何执行主机");
    demoRunSeq += 1;
    const runId = `demo-run-${demoRunSeq}`;
    const info: RunInfo = {
      runId,
      status: "running",
      taskCode: input.taskCode,
      md5: input.md5,
      command: input.command,
      startedAtMs: Date.now(),
    };
    demoRuns.set(runId, info);
    const hostLabels = input.hosts.map((host) => host.ip);
    emit("automation:state", {
      runId,
      status: "running",
      hosts: hostLabels.map((host) => ({ host, state: "running" })),
    });
    const logs = [
      "[INFO] 演示模式：开始执行任务",
      `[INFO] 参数: ${JSON.stringify(input.params)}`,
      `[INFO] 主机: ${hostLabels.join(", ")}`,
      "[INFO] 演示执行完成",
    ];
    logs.forEach((text, index) => {
      window.setTimeout(() => {
        emit("automation:log", {
          runId,
          host: hostLabels[0] ?? "demo",
          seq: index,
          level: index === logs.length - 1 ? "info" : "info",
          text,
          timestampMs: Date.now(),
        });
      }, index * 180);
    });
    window.setTimeout(
      () => {
        const result: RunSummary = {
          schema: "sshtool/v1",
          summary: { hosts: hostLabels.length, ok: hostLabels.length, failed: 0, changed: 0 },
          hosts: hostLabels.map((ip) => ({
            ip,
            status: "ok",
            changed: 0,
            tasks: [
              {
                name: "演示任务",
                status: "ok",
                ok: 1,
                changed: 0,
                skipped: 0,
                ignored: 0,
                failed: 0,
                steps: [
                  {
                    index: 0,
                    label: "run: echo",
                    status: "ok",
                    stdoutTail: "hello",
                  },
                ],
              },
            ],
          })),
        };
        const finishedAtMs = Date.now();
        const record: HistoryRecord = {
          historyId: runId,
          projectId: input.projectId ?? "",
          projectName: input.projectName ?? "",
          taskCode: input.taskCode,
          taskName: input.taskCode,
          md5: input.md5,
          command: input.command,
          params: input.params,
          outputLog: logs.join("\n"),
          selectedHosts: hostLabels,
          status: "success",
          startedAtMs: info.startedAtMs,
          finishedAtMs,
          logUploaded: false,
          result,
        };
        demoHistory.unshift(record);
        demoRuns.delete(runId);
        emit("automation:state", {
          runId,
          status: "success",
          hosts: hostLabels.map((host) => ({ host, state: "done" })),
        });
        emit("automation:done", { runId, status: "success", historyId: runId, result });
      },
      logs.length * 180 + 120,
    );
    return info;
  }

  async function automationStop(runId: string): Promise<void> {
    const info = demoRuns.get(runId);
    if (info) info.status = "stopped";
    demoRuns.delete(runId);
    emit("automation:state", { runId, status: "stopped", hosts: [] });
    emit("automation:done", {
      runId,
      status: "stopped",
      historyId: runId,
      result: {
        schema: "sshtool/v1",
        summary: { hosts: 0, ok: 0, failed: 0, changed: 0 },
        hosts: [],
      },
    });
  }

  async function automationRunsList(): Promise<RunInfo[]> {
    return Array.from(demoRuns.values());
  }

  async function on<K extends AppEventName>(
    event: K,
    handler: (payload: AppEventMap[K]) => void,
  ): Promise<() => void> {
    const set = listeners.get(event) ?? new Set<AnyHandler>();
    set.add(handler as AnyHandler);
    listeners.set(event, set);
    return () => {
      set.delete(handler as AnyHandler);
    };
  }

  // -------------------------------------------------------------------------
  // AI assistant demo (in-memory; simulates streaming + a read tool call).

  const demoAiConversations = new Map<
    string,
    { summary: AiConversationSummary; messages: AiConversationDetail["messages"] }
  >();
  const demoAiRuns = new Map<
    string,
    { timers: ReturnType<typeof setTimeout>[]; cancelled: boolean; conversationId: string }
  >();
  const demoAiAudit: AiAuditRecord[] = [];
  const demoAiReports: AiReportDetail[] = [];
  const demoAiProvider: AiConfig["provider"] = {
    protocol: "openai",
    baseUrl: "https://api.deepseek.com",
    model: "deepseek-chat",
    timeoutMs: 120_000,
    maxTokens: null,
  };
  let demoAiConfig: AiConfig = {
    enabled: false,
    mcpEnabled: false,
    mcpHttpEnabled: false,
    mcpHttpPort: 8330,
    autonomy: "confirm",
    provider: { ...demoAiProvider },
    profiles: [{ id: "default", name: "默认配置", provider: { ...demoAiProvider } }],
    activeProfileId: "default",
    capabilities: {
      workspace: true,
      scans: true,
      networkTools: true,
      ssh: true,
      database: true,
      mqtt: true,
      automation: true,
      fileserver: true,
      localFiles: true,
    },
    maxSteps: 12,
    skillsFromCwd: true,
    skillsDir: "",
    autoCompact: true,
    autoCompactChars: 200_000,
  };
  let demoAiSequence = 0;

  function demoAiNextId(prefix: string): string {
    demoAiSequence += 1;
    return `${prefix}-${Date.now().toString(36)}-${demoAiSequence}`;
  }

  function demoAiSecretKey(profileId: string): string {
    return profileId === "default" ? "ai.provider.apiKey" : `ai.provider.${profileId}.apiKey`;
  }

  function demoAiConfigView(): AiConfigView {
    const apiKeysConfigured: Record<string, boolean> = {};
    for (const profile of demoAiConfig.profiles) {
      apiKeysConfigured[profile.id] =
        (demoSecrets.get(demoAiSecretKey(profile.id)) ?? "").trim().length > 0;
    }
    const apiKeyConfigured = Boolean(apiKeysConfigured[demoAiConfig.activeProfileId]);
    return { config: clone(demoAiConfig), apiKeyConfigured, apiKeysConfigured };
  }

  async function aiConfigGet(): Promise<AiConfigView> {
    await demoWait(40);
    return demoAiConfigView();
  }

  async function aiConfigSave(config: AiConfig): Promise<AiConfigView> {
    demoAiConfig = normalizeAiConfig(config);
    return demoAiConfigView();
  }

  async function aiInventorySync(_inventory: AiInventory): Promise<void> {
    return;
  }

  async function aiOllamaModels(baseUrl?: string | null): Promise<AiOllamaModel[]> {
    await demoWait(160);
    const base = (baseUrl ?? demoAiConfig.provider.baseUrl).trim();
    if (!base) throw new Error("请先填写 Ollama Base URL");
    const now = new Date().toISOString();
    return [
      {
        name: "qwen2.5:7b",
        size: 4_680_000_000,
        modifiedAt: now,
        parameterSize: "7.6B",
        quantizationLevel: "Q4_K_M",
      },
      {
        name: "llama3.1:8b",
        size: 4_920_000_000,
        modifiedAt: now,
        parameterSize: "8.0B",
        quantizationLevel: "Q4_K_M",
      },
    ];
  }

  async function aiOllamaPullModel(model: string, _baseUrl?: string | null): Promise<string> {
    await demoWait(600);
    const name = model.trim();
    if (!name) throw new Error("请先填写要拉取的模型名称");
    return name;
  }

  async function aiMcpHttpStatus(): Promise<AiMcpHttpStatus> {
    if (!demoAiConfig.mcpHttpEnabled) {
      return { running: false, port: null, urls: [], error: null };
    }
    const port = demoAiConfig.mcpHttpPort;
    return {
      running: true,
      port,
      urls: [`http://127.0.0.1:${port}/mcp`],
      error: null,
    };
  }

  async function aiTestConnection(
    provider?: AiProviderConfig | null,
    _profileId?: string | null,
  ): Promise<string> {
    const target = provider ?? demoAiConfig.provider;
    if (!target.baseUrl.trim() || !target.model.trim()) {
      throw new Error("请先填写 Base URL 与模型名称");
    }
    await demoWait(260);
    return "连接成功（浏览器演示模式，未实际请求模型）";
  }

  async function aiChatSend(request: AiChatRequest): Promise<AiChatStart> {
    if (!demoAiConfig.enabled) {
      throw new Error("AI 助手未启用：请先在 设置 → AI 助手 中开启并配置提供方");
    }
    const text = request.message.trim();
    const attachments = request.attachments ?? [];
    if (!text && !attachments.length) throw new Error("消息不能为空");
    let conversation = request.conversationId
      ? demoAiConversations.get(request.conversationId)
      : undefined;
    const now = Date.now();
    if (!conversation) {
      const id = demoAiNextId("demo-conv");
      conversation = {
        summary: {
          id,
          title: text ? text.slice(0, 32) : "图片消息",
          createdAtMs: now,
          updatedAtMs: now,
          messageCount: 0,
        },
        messages: [],
      };
      demoAiConversations.set(id, conversation);
    }
    const conv = conversation;
    const conversationId = conv.summary.id;
    conv.messages.push({
      id: demoAiNextId("m"),
      conversationId,
      role: "user",
      content: text,
      ...(attachments.length ? { attachments } : {}),
      createdAtMs: now,
    });
    conv.summary.messageCount = conv.messages.length;
    conv.summary.updatedAtMs = now;
    const runId = demoAiNextId("demo-run");
    const callId = demoAiNextId("call-demo");
    const timers: ReturnType<typeof setTimeout>[] = [];
    const run = { timers, cancelled: false, conversationId };
    demoAiRuns.set(runId, run);
    const reply = `（演示模式模拟回复）已收到：“${text}${attachments.length ? `（附带 ${attachments.length} 张图片）` : ""}”。\n\n桌面版会调用真实 OpenAI 兼容模型与软件内置工具完成诊断、确认与复测；浏览器演示模式仅展示事件流与界面。`;
    timers.push(
      setTimeout(() => {
        if (run.cancelled) return;
        emit("ai:reasoning", {
          runId,
          conversationId,
          step: 0,
          delta: "正在分析用户描述并准备调用工作区快照工具获取当前状态…",
        });
      }, 60),
    );
    timers.push(
      setTimeout(() => {
        if (run.cancelled) return;
        emit("ai:tool_call", {
          runId,
          conversationId,
          callId,
          name: "workspace_snapshot",
          feature: "workspace",
          risk: "read",
          sensitive: false,
          arguments: {},
          summary: "workspace_snapshot {}",
          needsApproval: false,
          status: "running",
        });
      }, 120),
    );
    timers.push(
      setTimeout(() => {
        if (run.cancelled) return;
        emit("ai:tool_result", {
          runId,
          conversationId,
          callId,
          name: "workspace_snapshot",
          status: "ok",
          output: JSON.stringify({ sessions: [], note: "demo" }),
          elapsedMs: 24,
          approved: null,
        });
        demoAiAudit.unshift({
          id: demoAiAudit.length + 1,
          runId,
          conversationId,
          callId,
          toolName: "workspace_snapshot",
          feature: "workspace",
          risk: "read",
          sensitive: false,
          arguments: {},
          result: JSON.stringify({ sessions: [], note: "demo" }),
          status: "ok",
          approved: null,
          caller: "assistant",
          elapsedMs: 24,
          createdAtMs: Date.now(),
        });
      }, 360),
    );
    const chunks = reply.match(/[\s\S]{1,8}/g) ?? [reply];
    chunks.forEach((chunk, index) => {
      timers.push(
        setTimeout(
          () => {
            if (run.cancelled) return;
            emit("ai:delta", { runId, conversationId, delta: chunk });
            if (index === chunks.length - 1) {
              const ts = Date.now();
              conv.messages.push({
                id: demoAiNextId("m"),
                conversationId,
                role: "assistant",
                content: reply,
                toolCalls: [{ id: callId, name: "workspace_snapshot", arguments: "{}" }],
                createdAtMs: ts,
              });
              conv.messages.push({
                id: demoAiNextId("m"),
                conversationId,
                role: "tool",
                content: JSON.stringify({ sessions: [], note: "demo" }),
                toolCallId: callId,
                name: "workspace_snapshot",
                createdAtMs: ts,
              });
              conv.summary.messageCount = conv.messages.length;
              conv.summary.updatedAtMs = ts;
              emit("ai:done", { runId, conversationId, status: "completed", error: null });
              demoAiRuns.delete(runId);
            }
          },
          520 + index * 38,
        ),
      );
    });
    return { runId, conversationId };
  }

  async function aiChatSteer(
    runId: string,
    message: string,
    attachments: AiAttachment[] = [],
  ): Promise<void> {
    const run = demoAiRuns.get(runId);
    if (!run) throw new Error("当前没有正在运行的对话，请重新发送消息");
    const text = message.trim();
    if (!text && !attachments.length) throw new Error("消息不能为空");
    const entry = demoAiConversations.get(run.conversationId);
    if (!entry) throw new Error("会话不存在或已删除");
    entry.messages.push({
      id: demoAiNextId("m"),
      conversationId: run.conversationId,
      role: "user",
      content: text,
      ...(attachments.length ? { attachments } : {}),
      createdAtMs: Date.now(),
    });
    entry.summary.messageCount = entry.messages.length;
    entry.summary.updatedAtMs = Date.now();
  }

  async function aiChatStop(runId: string): Promise<boolean> {
    const run = demoAiRuns.get(runId);
    if (!run) return false;
    run.cancelled = true;
    for (const timer of run.timers) clearTimeout(timer);
    demoAiRuns.delete(runId);
    emit("ai:done", {
      runId,
      conversationId: run.conversationId,
      status: "cancelled",
      error: null,
    });
    return true;
  }

  async function aiApprovalRespond(): Promise<boolean> {
    return false;
  }

  async function aiConversationsList(): Promise<AiConversationSummary[]> {
    return Array.from(demoAiConversations.values())
      .map((entry) => ({ ...entry.summary }))
      .sort((a, b) => b.updatedAtMs - a.updatedAtMs);
  }

  async function aiConversationGet(id: string): Promise<AiConversationDetail> {
    const entry = demoAiConversations.get(id);
    if (!entry) throw new Error("会话不存在");
    return {
      ...entry.summary,
      messages: clone(entry.messages),
    };
  }

  async function aiConversationDelete(id: string): Promise<void> {
    demoAiConversations.delete(id);
  }

  async function aiConversationCompact(id: string) {
    return {
      compacted: false,
      compactedMessages: 0,
      conversation: await aiConversationGet(id),
    };
  }

  async function aiAuditList(limit?: number): Promise<AiAuditRecord[]> {
    return clone(demoAiAudit.slice(0, limit ?? 200));
  }

  function reportSummary(report: AiReportDetail): AiReportSummary {
    return {
      id: report.id,
      conversationId: report.conversationId,
      title: report.title,
      problem: report.problem,
      rootCause: report.rootCause,
      summary: report.summary,
      relatedAlertIds: report.relatedAlertIds,
      relatedHistoryIds: report.relatedHistoryIds,
      createdAtMs: report.createdAtMs,
    };
  }

  async function aiReportsList(query?: string): Promise<AiReportSummary[]> {
    const needle = query?.trim().toLowerCase();
    return demoAiReports
      .filter((report) =>
        !needle
          ? true
          : [report.title, report.problem, report.rootCause, report.summary, report.content]
              .join(" ")
              .toLowerCase()
              .includes(needle),
      )
      .map(reportSummary);
  }

  async function aiReportGet(id: string): Promise<AiReportDetail> {
    const report = demoAiReports.find((item) => item.id === id);
    if (!report) throw new Error("诊断报告不存在");
    return clone(report);
  }

  async function aiReportDelete(id: string): Promise<void> {
    const index = demoAiReports.findIndex((item) => item.id === id);
    if (index >= 0) demoAiReports.splice(index, 1);
  }

  async function aiDiagnosticsList(): Promise<[]> {
    return [];
  }

  async function aiDiagnosticsClear(): Promise<void> {
    // Demo mode has no persisted backend diagnostics.
  }

  return {
    mode: "demo",
    boot,
    listSerialPorts,
    createSession,
    deleteSession,
    connectSession,
    disconnectSession,
    updateSession,
    writeSlaveValue,
    saveTextFile,
    openTextFile,
    readFileBase64,
    writeFileBase64,
    setPolling,
    readOnce,
    setDefinitionEnabled,
    createDefinition,
    updateDefinition,
    deleteDefinition,
    scanSlaveIds,
    scanAddresses,
    scanBaudRates,
    scanNetwork,
    cancelScan,
    toolDnsQuery,
    toolTelnetTest,
    toolHttpRequest,
    toolPingStart,
    toolLatencyStart,
    toolTracerouteStart,
    toolTaskCancel,
    toolArpCapabilities,
    toolArpScan,
    toolHashStart,
    toolSearchStart,
    toolFileserverStart,
    toolFileserverStop,
    toolFileserverStatus,
    toolMqttStart,
    toolMqttStop,
    toolMqttPublish,
    toolMqttSubscribe,
    toolMqttUnsubscribe,
    toolPublicIp,
    toolSshExecute,
    toolLanDiscovery,
    toolSpeedtestRun,
    toolSslCert,
    toolSnmpQuery,
    toolTextConvert,
    toolFsList,
    toolFsRename,
    toolPortList,
    toolSshConnect,
    toolSshList,
    toolSshWrite,
    toolSshResize,
    toolSshDisconnect,
    toolSshSftpList,
    toolSshSftpMkdir,
    toolSshSftpRemove,
    toolSshSftpRename,
    toolSshSftpReadFile,
    toolSshSftpWriteFile,
    toolSshUpload,
    toolSshDownload,
    toolSshSetCwdTracking,
    toolSshReadOutput,
    toolSshMcpTools,
    toolSshMcpCall,
    toolDbConnect,
    toolDbList,
    toolDbDisconnect,
    toolDbDatabases,
    toolDbTables,
    toolDbQuery,
    toolDbTableData,
    toolDbTableMeta,
    toolDbUpdateRow,
    toolDbInsertRow,
    toolDbDeleteRow,
    toolDbCreateDatabase,
    toolDbCompareStructure,
    toolDbCompareData,
    toolDbExportSql,
    toolDbImportSql,
    secretSave,
    secretLoad,
    secretDelete,
    toolMdPdfPreview,
    toolMdPdf,
    saveBase64File,
    toolScreenshotCapture,
    toolScreenshotCopy,
    toolDiffCompare,
    toolDiffCreatePatch,
    toolDiffApplyPatch,
    automationTasksList,
    automationTaskDownload,
    automationTaskDeleteLocal,
    automationTaskImportZip,
    automationTaskExportZip,
    automationTaskValidate,
    automationTaskLoadSource,
    automationTaskSave,
    automationAnnouncements,
    automationProjectsList,
    automationProjectCreate,
    automationProjectUpdate,
    automationProjectDelete,
    automationHistoryList,
    automationHistoryDetail,
    automationHistoryDelete,
    automationHistoryHostLogs,
    automationHistoryExportPackage,
    automationHostAudit,
    automationHistoryRetryUpload,
    automationRun,
    automationStop,
    automationRunsList,
    aiConfigGet,
    aiConfigSave,
    aiInventorySync,
    aiOllamaModels,
    aiOllamaPullModel,
    aiMcpHttpStatus,
    aiTestConnection,
    aiChatSend,
    aiChatSteer,
    aiChatStop,
    aiApprovalRespond,
    aiConversationsList,
    aiConversationGet,
    aiConversationDelete,
    aiConversationCompact,
    aiAuditList,
    aiReportsList,
    aiReportGet,
    aiReportDelete,
    aiDiagnosticsList,
    aiDiagnosticsClear,
    pickSavePath,
    pickFile,
    pickDirectory,
    readTextFile,
    writeRegister,
    writeCustom,
    startDebug,
    stopDebug,
    sendDebug,
    startNetwork,
    stopNetwork,
    sendNetwork,
    on,
  };
}
