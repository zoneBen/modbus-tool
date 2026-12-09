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
