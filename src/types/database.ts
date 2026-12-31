export type DbEngine = "mysql" | "sqlite";

export interface DbConnectInput {
  engine: DbEngine;
  name?: string;
  host: string;
  port: number;
  username: string;
  password?: string;
  database: string;
  filePath: string;
  create: boolean;
  tls: boolean;
  timeoutMs: number;
}

export interface DbConnectionState {
  sessionId: string;
  name?: string;
  engine: string;
  host?: string;
  port?: number;
  database?: string;
  filePath?: string;
  serverVersion?: string;
  status: string;
  detail?: string;
  connectedAtMs: number;
}

export interface DbDatabase {
  name: string;
}

export interface DbTable {
  name: string;
  kind: "table" | "view" | string;
}

export interface DbColumnMeta {
  name: string;
  dataType: string;
}

export interface DbCell {
  text: string | null;
  kind: string;
}

export interface DbQueryResult {
  columns: DbColumnMeta[];
  rows: DbCell[][];
  rowsAffected: number;
  lastInsertId?: number;
  elapsedMs: number;
  truncated: boolean;
  statementKind: "select" | "write" | "other" | string;
  totalRows?: number;
}

export interface DbQueryInput {
  sessionId: string;
  database?: string;
  sql: string;
  maxRows: number;
  timeoutMs: number;
}

export interface DbTableDataInput {
  sessionId: string;
  database?: string;
  table: string;
  limit: number;
  offset: number;
}

export interface DbTab {
  id: string;
  kind: "sql" | "table";
  title: string;
  database?: string;
  table?: string;
}

export interface DbColumnDef {
  name: string;
  dataType: string;
  nullable: boolean;
  primaryKey: boolean;
  defaultValue?: string;
  extra?: string;
}

export interface DbTableMeta {
  database?: string;
  table: string;
  columns: DbColumnDef[];
  primaryKeys: string[];
}

export interface DbUpdateValueInput {
  column: string;
  value: string | null;
}

export interface DbUpdateRowInput {
  sessionId: string;
  database?: string;
  table: string;
  primaryKeys: DbUpdateValueInput[];
  changes: DbUpdateValueInput[];
}

export interface DbUpdateRowResult {
  rowsAffected: number;
  elapsedMs: number;
}

export interface DbCompareSummary {
  same: number;
  changed: number;
  missingSource: number;
  missingTarget: number;
}

export interface DbStructureTableDiff {
  table: string;
  status: "same" | "changed" | "missingSource" | "missingTarget" | string;
  source?: DbColumnDef[];
  target?: DbColumnDef[];
  changes: string[];
}

export interface DbStructureCompareResult {
  source: string;
  target: string;
  tables: DbStructureTableDiff[];
  summary: DbCompareSummary;
}

export interface DbCompareInput {
  sourceSessionId: string;
  sourceDatabase?: string;
  targetSessionId: string;
  targetDatabase?: string;
}

export interface DbDataCompareInput {
  sourceSessionId: string;
  sourceDatabase?: string;
  sourceTable: string;
  targetSessionId: string;
  targetDatabase?: string;
  targetTable: string;
  limit: number;
}

export interface DbCellChange {
  column: string;
  source: DbCell;
  target: DbCell;
}

export interface DbDataRowDiff {
  key: string;
  status: "added" | "removed" | "changed" | string;
  source?: DbCell[];
  target?: DbCell[];
  changes: DbCellChange[];
}

export interface DbDataCompareResult {
  sourceTable: string;
  targetTable: string;
  columns: string[];
  primaryKeys: string[];
  rows: DbDataRowDiff[];
  summary: DbCompareSummary;
  truncated: boolean;
}

export interface DbExportInput {
  sessionId: string;
  database?: string;
  tables: string[];
  includeSchema: boolean;
  includeData: boolean;
  filePath: string;
}

export interface DbExportResult {
  filePath: string;
  tables: string[];
  rows: number;
  bytes: number;
  elapsedMs: number;
}

export interface DbImportInput {
  sessionId: string;
  database?: string;
  filePath: string;
  stopOnError: boolean;
}

export interface DbImportResult {
  executed: number;
  failed: number;
  errors: string[];
  elapsedMs: number;
}

export interface DbCreateDatabaseInput {
  sessionId: string;
  name: string;
  charset?: string;
  collation?: string;
}

export interface DbInsertRowInput {
  sessionId: string;
  database?: string;
  table: string;
  values: DbUpdateValueInput[];
}

export interface DbInsertRowResult {
  rowsAffected: number;
  lastInsertId?: number;
  elapsedMs: number;
}

export interface DbDeleteRowInput {
  sessionId: string;
  database?: string;
  table: string;
  primaryKeys: DbUpdateValueInput[];
}
