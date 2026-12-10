import type { DbCell } from "@/types/database";

export type DbSqlEngine = "mysql" | "sqlite" | string;

export function quoteIdent(engine: DbSqlEngine, name: string): string {
  if (engine === "mysql") return `\`${name.replace(/`/g, "``")}\``;
  return `"${name.replace(/"/g, '""')}"`;
}

export function qualifiedTable(
  engine: DbSqlEngine,
  database: string | undefined,
  table: string,
): string {
  const quoted = quoteIdent(engine, table);
  return database ? `${quoteIdent(engine, database)}.${quoted}` : quoted;
}

export function sqlLiteral(engine: DbSqlEngine, cell: DbCell | undefined): string {
  if (!cell || cell.text === null) return "NULL";
  switch (cell.kind) {
    case "int":
    case "float":
    case "decimal":
      return cell.text;
    case "bytes":
      return `X'${cell.text.replace(/[^0-9a-f]/gi, "").toUpperCase()}'`;
    default: {
      const escaped =
        engine === "mysql"
          ? cell.text.replace(/\\/g, "\\\\").replace(/'/g, "''")
          : cell.text.replace(/'/g, "''");
      return `'${escaped}'`;
    }
  }
}

function whereClause(
  engine: DbSqlEngine,
  columns: string[],
  row: DbCell[],
  primaryKeys: string[],
): string | null {
  if (!primaryKeys.length) return null;
  const parts = primaryKeys.map((key) => {
    const index = columns.indexOf(key);
    if (index === -1) return `${quoteIdent(engine, key)} IS NULL`;
    const cell = row[index];
    if (!cell || cell.text === null) return `${quoteIdent(engine, key)} IS NULL`;
    return `${quoteIdent(engine, key)} = ${sqlLiteral(engine, cell)}`;
  });
  return parts.join(" AND ");
}

export function buildInsert(
  engine: DbSqlEngine,
  database: string | undefined,
  table: string,
  columns: string[],
  row: DbCell[],
): string {
  const target = qualifiedTable(engine, database, table);
  const names = columns.map((column) => quoteIdent(engine, column)).join(", ");
  const values = columns.map((_, index) => sqlLiteral(engine, row[index])).join(", ");
  return `INSERT INTO ${target} (${names}) VALUES (${values});`;
}

export function buildUpdate(
  engine: DbSqlEngine,
  database: string | undefined,
  table: string,
  columns: string[],
  row: DbCell[],
  primaryKeys: string[],
): string | null {
  const where = whereClause(engine, columns, row, primaryKeys);
  if (!where) return null;
  const assignments = columns
    .filter((column) => !primaryKeys.includes(column))
    .map((column) => {
      const index = columns.indexOf(column);
      return `${quoteIdent(engine, column)} = ${sqlLiteral(engine, row[index])}`;
    });
  if (!assignments.length) return null;
  return `UPDATE ${qualifiedTable(engine, database, table)} SET ${assignments.join(", ")} WHERE ${where};`;
}

export function buildDelete(
  engine: DbSqlEngine,
  database: string | undefined,
  table: string,
  columns: string[],
  row: DbCell[],
  primaryKeys: string[],
): string | null {
  const where = whereClause(engine, columns, row, primaryKeys);
  if (!where) return null;
  return `DELETE FROM ${qualifiedTable(engine, database, table)} WHERE ${where};`;
}

export function buildSelect(
  engine: DbSqlEngine,
  database: string | undefined,
  table: string,
  columns: string[],
  row: DbCell[],
  primaryKeys: string[],
): string | null {
  const where = whereClause(engine, columns, row, primaryKeys);
  if (!where) return null;
  return `SELECT * FROM ${qualifiedTable(engine, database, table)} WHERE ${where};`;
}

export function buildSelectAll(
  engine: DbSqlEngine,
  database: string | undefined,
  table: string,
): string {
  return `SELECT * FROM ${qualifiedTable(engine, database, table)} LIMIT 100;`;
}
