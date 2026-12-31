use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write as IoWrite;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mysql_async::consts::ColumnType;
use mysql_async::prelude::*;
use mysql_async::{Column, Conn, Opts, OptsBuilder, Params, Row, SslOpts, Value as MyValue};
use rusqlite::Connection;
use rusqlite::params_from_iter;
use rusqlite::types::{Value as SqlValue, ValueRef};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

use super::model::{
    DbCellChangeDto, DbCellDto, DbColumnDefDto, DbColumnMetaDto, DbCompareInput,
    DbCompareSummaryDto, DbConnectInput, DbConnectionStateDto, DbCreateDatabaseInput,
    DbDataCompareInput, DbDataCompareResultDto, DbDataRowDiffDto, DbDatabaseDto, DbDeleteRowInput,
    DbExportInput, DbExportResultDto, DbImportInput, DbImportResultDto, DbInsertRowInput,
    DbInsertRowResultDto, DbQueryInput, DbQueryResultDto, DbStructureCompareResultDto,
    DbStructureTableDiffDto, DbTableDataInput, DbTableDto, DbTableMetaDto, DbUpdateRowInput,
    DbUpdateRowResultDto, DbUpdateValueInput, ToolErrorDto, ToolResult,
};

const MAX_CELL_TEXT: usize = 16 * 1024;

/// Driver abstraction. PostgreSQL and Oracle can be added as new variants without
/// changing the command surface or the frontend contract.
enum DbDriver {
    MySql(MysqlSession),
    Sqlite(SqliteSession),
}

struct MysqlSession {
    conn: AsyncMutex<Conn>,
    current_db: Mutex<Option<String>>,
}

struct SqliteSession {
    conn: Arc<Mutex<Connection>>,
}

struct DbRuntime {
    session_id: String,
    name: Option<String>,
    engine: &'static str,
    host: Option<String>,
    port: Option<u16>,
    database: Option<String>,
    file_path: Option<String>,
    server_version: Option<String>,
    connected_at_ms: u64,
    driver: DbDriver,
}

impl DbRuntime {
    fn state(&self, status: &str, detail: Option<String>) -> DbConnectionStateDto {
        DbConnectionStateDto {
            session_id: self.session_id.clone(),
            name: self.name.clone(),
            engine: self.engine.to_owned(),
            host: self.host.clone(),
            port: self.port,
            database: self.database.clone(),
            file_path: self.file_path.clone(),
            server_version: self.server_version.clone(),
            status: status.to_owned(),
            detail,
            connected_at_ms: self.connected_at_ms,
        }
    }
}

pub struct DatabaseManager {
    sessions: Mutex<HashMap<String, Arc<DbRuntime>>>,
}

impl DatabaseManager {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub async fn connect(&self, input: DbConnectInput) -> ToolResult<DbConnectionStateDto> {
        let engine = input.engine.trim().to_ascii_lowercase();
        let runtime = match engine.as_str() {
            "mysql" => self.connect_mysql(input).await?,
            "sqlite" => self.connect_sqlite(input)?,
            other => {
                return Err(ToolErrorDto::new(
                    "dbInvalidEngine",
                    format!("Unsupported database engine: {other}"),
                ));
            }
        };
        let session_id = runtime.session_id.clone();
        let state = runtime.state("connected", None);
        {
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            sessions.insert(session_id, Arc::new(runtime));
        }
        Ok(state)
    }

    async fn connect_mysql(&self, input: DbConnectInput) -> ToolResult<DbRuntime> {
        let host = input.host.trim().to_owned();
        if host.is_empty() {
            return Err(ToolErrorDto::new("invalidHost", "MySQL host is required"));
        }
        let port = if input.port == 0 { 3306 } else { input.port };
        let username = input.username.trim().to_owned();
        let database = input.database.trim().to_owned();
        let mut builder = OptsBuilder::default()
            .ip_or_hostname(host.clone())
            .tcp_port(port)
            .user(Some(username.clone()))
            .pass(Some(input.password.clone().unwrap_or_default()))
            .prefer_socket(false)
            .tcp_nodelay(true);
        if !database.is_empty() {
            builder = builder.db_name(Some(database.clone()));
        }
        if input.tls {
            builder = builder.ssl_opts(Some(SslOpts::default()));
        }
        let opts: Opts = builder.into();
        let timeout = Duration::from_millis(input.timeout_ms.clamp(5_000, 60_000));
        let mut conn = tokio::time::timeout(timeout, Conn::new(opts))
            .await
            .map_err(|_| ToolErrorDto::new("dbTimeout", "MySQL connection timed out"))?
            .map_err(|error| ToolErrorDto::new("dbConnect", error.to_string()))?;
        let server_version: Option<String> = conn
            .query_first("SELECT VERSION()")
            .await
            .map_err(|error| ToolErrorDto::new("dbConnect", error.to_string()))?;
        let session_id = Uuid::new_v4().to_string();
        let name = input
            .name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| Some(format!("{username}@{host}:{port}")));
        Ok(DbRuntime {
            session_id,
            name,
            engine: "mysql",
            host: Some(host),
            port: Some(port),
            database: (!database.is_empty()).then_some(database.clone()),
            file_path: None,
            server_version,
            connected_at_ms: now_ms(),
            driver: DbDriver::MySql(MysqlSession {
                conn: AsyncMutex::new(conn),
                current_db: Mutex::new((!database.is_empty()).then_some(database)),
            }),
        })
    }

    fn connect_sqlite(&self, input: DbConnectInput) -> ToolResult<DbRuntime> {
        let path = input.file_path.trim().to_owned();
        if path.is_empty() {
            return Err(ToolErrorDto::new(
                "invalidPath",
                "SQLite file path is required",
            ));
        }
        if path != ":memory:" && !input.create && !Path::new(&path).exists() {
            return Err(ToolErrorDto::new(
                "dbFileMissing",
                "SQLite database file does not exist",
            ));
        }
        let conn = Connection::open(&path)
            .map_err(|error| ToolErrorDto::new("dbConnect", error.to_string()))?;
        conn.busy_timeout(Duration::from_secs(5))
            .map_err(|error| ToolErrorDto::new("dbConnect", error.to_string()))?;
        let session_id = Uuid::new_v4().to_string();
        let name = input
            .name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                Path::new(&path)
                    .file_name()
                    .and_then(|value| value.to_str())
                    .map(str::to_owned)
            });
        Ok(DbRuntime {
            session_id,
            name,
            engine: "sqlite",
            host: None,
            port: None,
            database: Some("main".to_owned()),
            file_path: Some(path),
            server_version: Some(rusqlite::version().to_owned()),
            connected_at_ms: now_ms(),
            driver: DbDriver::Sqlite(SqliteSession {
                conn: Arc::new(Mutex::new(conn)),
            }),
        })
    }

    pub fn list(&self) -> Vec<DbConnectionStateDto> {
        let mut states: Vec<DbConnectionStateDto> = self
            .sessions
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .values()
            .map(|runtime| runtime.state("connected", None))
            .collect();
        states.sort_by_key(|state| state.connected_at_ms);
        states
    }

    pub async fn disconnect(&self, session_id: &str) -> bool {
        self.sessions
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(session_id)
            .is_some()
    }

    pub async fn disconnect_all(&self) {
        self.sessions
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clear();
    }

    pub async fn databases(&self, session_id: &str) -> ToolResult<Vec<DbDatabaseDto>> {
        let session = self.session(session_id)?;
        match &session.driver {
            DbDriver::MySql(mysql) => {
                let mut conn = mysql.conn.lock().await;
                let names: Vec<String> = conn
                    .query("SHOW DATABASES")
                    .await
                    .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
                Ok(names
                    .into_iter()
                    .map(|name| DbDatabaseDto { name })
                    .collect())
            }
            DbDriver::Sqlite(_) => Ok(vec![DbDatabaseDto {
                name: "main".to_owned(),
            }]),
        }
    }

    pub async fn create_database(&self, input: DbCreateDatabaseInput) -> ToolResult<()> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(ToolErrorDto::new(
                "dbEmptyName",
                "Database name is required",
            ));
        }
        if name.chars().count() > 64 {
            return Err(ToolErrorDto::new(
                "dbInvalidName",
                "Database name is too long",
            ));
        }
        let session = self.session(&input.session_id)?;
        match &session.driver {
            DbDriver::MySql(mysql) => {
                let charset = sanitize_sql_keyword(input.charset.as_deref(), "charset")?;
                let collation = sanitize_sql_keyword(input.collation.as_deref(), "collation")?;
                let mut sql = format!("CREATE DATABASE {}", quote_mysql(name));
                if let Some(charset) = charset {
                    sql.push_str(&format!(" CHARACTER SET {charset}"));
                }
                if let Some(collation) = collation {
                    sql.push_str(&format!(" COLLATE {collation}"));
                }
                let mut conn = mysql.conn.lock().await;
                tokio::time::timeout(Duration::from_secs(30), conn.query_drop(sql))
                    .await
                    .map_err(|_| ToolErrorDto::new("dbTimeout", "Create database timed out"))?
                    .map_err(|error| ToolErrorDto::new("dbCreateDatabase", error.to_string()))
            }
            DbDriver::Sqlite(_) => Err(ToolErrorDto::new(
                "dbUnsupported",
                "SQLite connections are database files; create a new SQLite connection instead",
            )),
        }
    }

    pub async fn tables(
        &self,
        session_id: &str,
        database: Option<String>,
    ) -> ToolResult<Vec<DbTableDto>> {
        let session = self.session(session_id)?;
        match &session.driver {
            DbDriver::MySql(mysql) => {
                let database = database
                    .or_else(|| mysql.current_db.lock().ok().and_then(|value| value.clone()))
                    .ok_or_else(|| ToolErrorDto::new("dbDatabaseRequired", "Select a database"))?;
                let sql = format!("SHOW FULL TABLES FROM {}", quote_mysql(&database));
                let mut conn = mysql.conn.lock().await;
                let mut result = conn
                    .query_iter(sql)
                    .await
                    .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
                let mut tables = Vec::new();
                while let Some(row) = result
                    .next()
                    .await
                    .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
                {
                    let name: String = row.get(0).unwrap_or_default();
                    let kind: String = row.get(1).unwrap_or_default();
                    tables.push(DbTableDto {
                        name,
                        kind: if kind.eq_ignore_ascii_case("VIEW") {
                            "view".to_owned()
                        } else {
                            "table".to_owned()
                        },
                    });
                }
                Ok(tables)
            }
            DbDriver::Sqlite(sqlite) => {
                let conn = sqlite.conn.clone();
                tokio::task::spawn_blocking(move || {
                    let conn = conn.lock().unwrap_or_else(|poison| poison.into_inner());
                    let mut stmt = conn
                        .prepare(
                            "SELECT name, type FROM sqlite_master \
                             WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' \
                             ORDER BY name",
                        )
                        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
                    let mut rows = stmt
                        .query([])
                        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
                    let mut tables = Vec::new();
                    while let Some(row) = rows
                        .next()
                        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
                    {
                        tables.push(DbTableDto {
                            name: row.get::<_, String>(0).unwrap_or_default(),
                            kind: row.get::<_, String>(1).unwrap_or_default(),
                        });
                    }
                    Ok(tables)
                })
                .await
                .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
            }
        }
    }

    pub async fn query(&self, input: DbQueryInput) -> ToolResult<DbQueryResultDto> {
        let session = self.session(&input.session_id)?;
        let sql = input.sql.trim();
        if sql.is_empty() {
            return Err(ToolErrorDto::new("dbEmptySql", "SQL is empty"));
        }
        let max_rows = input.max_rows.clamp(1, 5_000);
        let timeout = Duration::from_millis(input.timeout_ms.clamp(1_000, 120_000));
        let started = Instant::now();
        match &session.driver {
            DbDriver::MySql(mysql) => {
                let mut conn = mysql.conn.lock().await;
                if let Some(database) = input
                    .database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    use_database(&mut conn, database).await?;
                    if let Ok(mut current) = mysql.current_db.lock() {
                        *current = Some(database.to_owned());
                    }
                }
                tokio::time::timeout(timeout, mysql_query(&mut conn, sql, max_rows, started))
                    .await
                    .map_err(|_| ToolErrorDto::new("dbTimeout", "SQL query timed out"))?
            }
            DbDriver::Sqlite(sqlite) => {
                let conn = sqlite.conn.clone();
                let sql = sql.to_owned();
                tokio::time::timeout(
                    timeout,
                    tokio::task::spawn_blocking(move || {
                        let conn = conn.lock().unwrap_or_else(|poison| poison.into_inner());
                        sqlite_query(&conn, &sql, max_rows, started)
                    }),
                )
                .await
                .map_err(|_| ToolErrorDto::new("dbTimeout", "SQL query timed out"))?
                .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
            }
        }
    }

    pub async fn table_data(&self, input: DbTableDataInput) -> ToolResult<DbQueryResultDto> {
        let session = self.session(&input.session_id)?;
        let limit = input.limit.clamp(1, 5_000);
        let offset = input.offset;
        let started = Instant::now();
        match &session.driver {
            DbDriver::MySql(mysql) => {
                let table = quote_mysql(&input.table);
                let sql = match input
                    .database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    Some(database) => format!(
                        "SELECT * FROM {}.{} LIMIT {limit} OFFSET {offset}",
                        quote_mysql(database),
                        table
                    ),
                    None => format!("SELECT * FROM {table} LIMIT {limit} OFFSET {offset}"),
                };
                let count_sql = match input
                    .database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    Some(database) => format!(
                        "SELECT COUNT(*) FROM {}.{}",
                        quote_mysql(database),
                        quote_mysql(&input.table)
                    ),
                    None => format!("SELECT COUNT(*) FROM {}", quote_mysql(&input.table)),
                };
                let mut conn = mysql.conn.lock().await;
                if let Some(database) = input
                    .database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    use_database(&mut conn, database).await?;
                }
                let total: Option<u64> = conn.query_first(&count_sql).await.ok().flatten();
                let mut data = mysql_query(&mut conn, &sql, limit, started).await?;
                data.total_rows = total;
                Ok(data)
            }
            DbDriver::Sqlite(sqlite) => {
                let conn = sqlite.conn.clone();
                let table = input.table.replace('"', "\"\"");
                let sql = format!("SELECT * FROM \"{table}\" LIMIT {limit} OFFSET {offset}");
                let count_sql = format!("SELECT COUNT(*) FROM \"{table}\"");
                tokio::task::spawn_blocking(move || {
                    let conn = conn.lock().unwrap_or_else(|poison| poison.into_inner());
                    let total: Option<u64> = conn
                        .query_row(&count_sql, [], |row| row.get::<_, i64>(0))
                        .ok()
                        .map(|value| value.max(0) as u64);
                    let mut data = sqlite_query(&conn, &sql, limit, started)?;
                    data.total_rows = total;
                    Ok::<DbQueryResultDto, ToolErrorDto>(data)
                })
                .await
                .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
            }
        }
    }

    pub async fn table_meta(
        &self,
        session_id: &str,
        database: Option<String>,
        table: &str,
    ) -> ToolResult<DbTableMetaDto> {
        let session = self.session(session_id)?;
        match &session.driver {
            DbDriver::MySql(mysql) => {
                let database = database
                    .or_else(|| mysql.current_db.lock().ok().and_then(|value| value.clone()))
                    .ok_or_else(|| ToolErrorDto::new("dbDatabaseRequired", "Select a database"))?;
                let mut conn = mysql.conn.lock().await;
                use_database(&mut conn, &database).await?;
                let columns = mysql_table_meta(&mut conn, &database, table).await?;
                let primary_keys = columns
                    .iter()
                    .filter(|column| column.primary_key)
                    .map(|column| column.name.clone())
                    .collect();
                Ok(DbTableMetaDto {
                    database: Some(database),
                    table: table.to_owned(),
                    columns,
                    primary_keys,
                })
            }
            DbDriver::Sqlite(sqlite) => {
                let conn = sqlite.conn.clone();
                let table_for_task = table.to_owned();
                let mut meta = tokio::task::spawn_blocking(move || {
                    let conn = conn.lock().unwrap_or_else(|poison| poison.into_inner());
                    sqlite_table_meta(&conn, &table_for_task)
                })
                .await
                .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))??;
                meta.database = Some("main".to_owned());
                Ok(meta)
            }
        }
    }

    pub async fn update_row(&self, input: DbUpdateRowInput) -> ToolResult<DbUpdateRowResultDto> {
        if input.changes.is_empty() {
            return Err(ToolErrorDto::new("dbNoChanges", "No columns to update"));
        }
        let meta = self
            .table_meta(&input.session_id, input.database.clone(), &input.table)
            .await?;
        if meta.primary_keys.is_empty() {
            return Err(ToolErrorDto::new(
                "dbNoPrimaryKey",
                "This table has no primary key; editing is disabled",
            ));
        }
        let known: BTreeSet<&str> = meta
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect();
        for change in &input.changes {
            if !known.contains(change.column.as_str()) {
                return Err(ToolErrorDto::new(
                    "dbUnknownColumn",
                    format!("Unknown column: {}", change.column),
                ));
            }
        }
        let primary_values = collect_primary_values(&meta.primary_keys, &input.primary_keys)?;

        let session = self.session(&input.session_id)?;
        let started = Instant::now();
        let affected = match &session.driver {
            DbDriver::MySql(mysql) => {
                let database = input
                    .database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| ToolErrorDto::new("dbDatabaseRequired", "Select a database"))?;
                let table_ref = format!("{}.{}", quote_mysql(database), quote_mysql(&input.table));
                let assignments = input
                    .changes
                    .iter()
                    .map(|change| format!("{} = ?", quote_mysql(&change.column)))
                    .collect::<Vec<_>>()
                    .join(", ");
                let wheres = meta
                    .primary_keys
                    .iter()
                    .map(|key| format!("{} = ?", quote_mysql(key)))
                    .collect::<Vec<_>>()
                    .join(" AND ");
                let sql = format!("UPDATE {table_ref} SET {assignments} WHERE {wheres}");
                let mut params = input
                    .changes
                    .iter()
                    .map(|change| mysql_value(change.value.as_deref()))
                    .collect::<Vec<_>>();
                params.extend(
                    primary_values
                        .iter()
                        .map(|value| mysql_value(value.value.as_deref())),
                );
                let mut conn = mysql.conn.lock().await;
                use_database(&mut conn, database).await?;
                tokio::time::timeout(
                    Duration::from_secs(30),
                    conn.exec_drop(sql, Params::Positional(params)),
                )
                .await
                .map_err(|_| ToolErrorDto::new("dbTimeout", "Update timed out"))?
                .map_err(|error| ToolErrorDto::new("dbUpdate", error.to_string()))?;
                conn.affected_rows()
            }
            DbDriver::Sqlite(sqlite) => {
                let conn = sqlite.conn.clone();
                let table = input.table.replace('"', "\"\"");
                let assignments = input
                    .changes
                    .iter()
                    .map(|change| format!("\"{}\" = ?", change.column.replace('"', "\"\"")))
                    .collect::<Vec<_>>()
                    .join(", ");
                let wheres = meta
                    .primary_keys
                    .iter()
                    .map(|key| format!("\"{}\" = ?", key.replace('"', "\"\"")))
                    .collect::<Vec<_>>()
                    .join(" AND ");
                let sql = format!("UPDATE \"{table}\" SET {assignments} WHERE {wheres}");
                let mut values = input
                    .changes
                    .iter()
                    .map(|change| sqlite_value(change.value.as_deref()))
                    .collect::<Vec<_>>();
                values.extend(
                    primary_values
                        .iter()
                        .map(|value| sqlite_value(value.value.as_deref())),
                );
                tokio::task::spawn_blocking(move || {
                    let conn = conn.lock().unwrap_or_else(|poison| poison.into_inner());
                    conn.execute(&sql, params_from_iter(values.iter()))
                        .map(|value| value as u64)
                        .map_err(|error| ToolErrorDto::new("dbUpdate", error.to_string()))
                })
                .await
                .map_err(|error| ToolErrorDto::new("dbUpdate", error.to_string()))??
            }
        };
        Ok(DbUpdateRowResultDto {
            rows_affected: affected,
            elapsed_ms: elapsed(started),
        })
    }

    pub async fn insert_row(&self, input: DbInsertRowInput) -> ToolResult<DbInsertRowResultDto> {
        let meta = self
            .table_meta(&input.session_id, input.database.clone(), &input.table)
            .await?;
        let known: BTreeSet<&str> = meta
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for value in &input.values {
            if !known.contains(value.column.as_str()) {
                return Err(ToolErrorDto::new(
                    "dbUnknownColumn",
                    format!("Unknown column: {}", value.column),
                ));
            }
            if !seen.insert(value.column.as_str()) {
                return Err(ToolErrorDto::new(
                    "dbDuplicateColumn",
                    format!("Duplicate column: {}", value.column),
                ));
            }
        }
        let session = self.session(&input.session_id)?;
        let started = Instant::now();
        match &session.driver {
            DbDriver::MySql(mysql) => {
                let database = input
                    .database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| ToolErrorDto::new("dbDatabaseRequired", "Select a database"))?;
                let table_ref = format!("{}.{}", quote_mysql(database), quote_mysql(&input.table));
                let sql = if input.values.is_empty() {
                    format!("INSERT INTO {table_ref} () VALUES ()")
                } else {
                    let columns = input
                        .values
                        .iter()
                        .map(|value| quote_mysql(&value.column))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let marks = vec!["?"; input.values.len()].join(", ");
                    format!("INSERT INTO {table_ref} ({columns}) VALUES ({marks})")
                };
                let params = Params::Positional(
                    input
                        .values
                        .iter()
                        .map(|value| mysql_value(value.value.as_deref()))
                        .collect::<Vec<_>>(),
                );
                let mut conn = mysql.conn.lock().await;
                use_database(&mut conn, database).await?;
                tokio::time::timeout(Duration::from_secs(30), conn.exec_drop(sql, params))
                    .await
                    .map_err(|_| ToolErrorDto::new("dbTimeout", "Insert timed out"))?
                    .map_err(|error| ToolErrorDto::new("dbInsert", error.to_string()))?;
                let rows_affected = conn.affected_rows();
                let last_insert_id = conn.last_insert_id();
                Ok(DbInsertRowResultDto {
                    rows_affected,
                    last_insert_id,
                    elapsed_ms: elapsed(started),
                })
            }
            DbDriver::Sqlite(sqlite) => {
                let conn = sqlite.conn.clone();
                let table = quote_sqlite(&input.table);
                let values_input: Vec<DbUpdateValueInput> = input.values.clone();
                tokio::task::spawn_blocking(move || {
                    let conn = conn.lock().unwrap_or_else(|poison| poison.into_inner());
                    let sql = if values_input.is_empty() {
                        format!("INSERT INTO {table} DEFAULT VALUES")
                    } else {
                        let columns = values_input
                            .iter()
                            .map(|value| quote_sqlite(&value.column))
                            .collect::<Vec<_>>()
                            .join(", ");
                        let marks = vec!["?"; values_input.len()].join(", ");
                        format!("INSERT INTO {table} ({columns}) VALUES ({marks})")
                    };
                    let values = values_input
                        .iter()
                        .map(|value| sqlite_value(value.value.as_deref()))
                        .collect::<Vec<_>>();
                    let affected = conn
                        .execute(&sql, params_from_iter(values.iter()))
                        .map_err(|error| ToolErrorDto::new("dbInsert", error.to_string()))?
                        as u64;
                    let last_insert_id = conn.last_insert_rowid();
                    Ok::<DbInsertRowResultDto, ToolErrorDto>(DbInsertRowResultDto {
                        rows_affected: affected,
                        last_insert_id: (last_insert_id > 0).then_some(last_insert_id as u64),
                        elapsed_ms: elapsed(started),
                    })
                })
                .await
                .map_err(|error| ToolErrorDto::new("dbInsert", error.to_string()))?
            }
        }
    }

    pub async fn delete_row(&self, input: DbDeleteRowInput) -> ToolResult<DbUpdateRowResultDto> {
        let meta = self
            .table_meta(&input.session_id, input.database.clone(), &input.table)
            .await?;
        if meta.primary_keys.is_empty() {
            return Err(ToolErrorDto::new(
                "dbNoPrimaryKey",
                "This table has no primary key; deleting is disabled",
            ));
        }
        let primary_values = collect_primary_values(&meta.primary_keys, &input.primary_keys)?;
        let session = self.session(&input.session_id)?;
        let started = Instant::now();
        let affected = match &session.driver {
            DbDriver::MySql(mysql) => {
                let database = input
                    .database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| ToolErrorDto::new("dbDatabaseRequired", "Select a database"))?;
                let table_ref = format!("{}.{}", quote_mysql(database), quote_mysql(&input.table));
                let wheres = meta
                    .primary_keys
                    .iter()
                    .map(|key| format!("{} = ?", quote_mysql(key)))
                    .collect::<Vec<_>>()
                    .join(" AND ");
                let sql = format!("DELETE FROM {table_ref} WHERE {wheres}");
                let params = Params::Positional(
                    primary_values
                        .iter()
                        .map(|value| mysql_value(value.value.as_deref()))
                        .collect::<Vec<_>>(),
                );
                let mut conn = mysql.conn.lock().await;
                use_database(&mut conn, database).await?;
                tokio::time::timeout(Duration::from_secs(30), conn.exec_drop(sql, params))
                    .await
                    .map_err(|_| ToolErrorDto::new("dbTimeout", "Delete timed out"))?
                    .map_err(|error| ToolErrorDto::new("dbDelete", error.to_string()))?;
                conn.affected_rows()
            }
            DbDriver::Sqlite(sqlite) => {
                let conn = sqlite.conn.clone();
                let table = quote_sqlite(&input.table);
                let wheres = meta
                    .primary_keys
                    .iter()
                    .map(|key| format!("{} = ?", quote_sqlite(key)))
                    .collect::<Vec<_>>()
                    .join(" AND ");
                let sql = format!("DELETE FROM {table} WHERE {wheres}");
                let values = primary_values
                    .iter()
                    .map(|value| sqlite_value(value.value.as_deref()))
                    .collect::<Vec<_>>();
                tokio::task::spawn_blocking(move || {
                    let conn = conn.lock().unwrap_or_else(|poison| poison.into_inner());
                    conn.execute(&sql, params_from_iter(values.iter()))
                        .map(|value| value as u64)
                        .map_err(|error| ToolErrorDto::new("dbDelete", error.to_string()))
                })
                .await
                .map_err(|error| ToolErrorDto::new("dbDelete", error.to_string()))??
            }
        };
        Ok(DbUpdateRowResultDto {
            rows_affected: affected,
            elapsed_ms: elapsed(started),
        })
    }

    pub async fn compare_structure(
        &self,
        input: DbCompareInput,
    ) -> ToolResult<DbStructureCompareResultDto> {
        let source_tables = self
            .tables(&input.source_session_id, input.source_database.clone())
            .await?;
        let target_tables = self
            .tables(&input.target_session_id, input.target_database.clone())
            .await?;
        let source_names: BTreeMap<String, DbTableDto> = source_tables
            .into_iter()
            .map(|table| (table.name.clone(), table))
            .collect();
        let target_names: BTreeMap<String, DbTableDto> = target_tables
            .into_iter()
            .map(|table| (table.name.clone(), table))
            .collect();
        let union: BTreeSet<String> = source_names
            .keys()
            .chain(target_names.keys())
            .cloned()
            .collect();
        let mut tables = Vec::new();
        let mut summary = DbCompareSummaryDto {
            same: 0,
            changed: 0,
            missing_source: 0,
            missing_target: 0,
        };
        for name in union {
            let source = if source_names.contains_key(&name) {
                Some(
                    self.table_meta(
                        &input.source_session_id,
                        input.source_database.clone(),
                        &name,
                    )
                    .await?
                    .columns,
                )
            } else {
                None
            };
            let target = if target_names.contains_key(&name) {
                Some(
                    self.table_meta(
                        &input.target_session_id,
                        input.target_database.clone(),
                        &name,
                    )
                    .await?
                    .columns,
                )
            } else {
                None
            };
            let (status, changes) = match (&source, &target) {
                (None, Some(_)) => ("missingSource", Vec::new()),
                (Some(_), None) => ("missingTarget", Vec::new()),
                (Some(source), Some(target)) => {
                    let changes = compare_columns(source, target);
                    (
                        if changes.is_empty() {
                            "same"
                        } else {
                            "changed"
                        },
                        changes,
                    )
                }
                (None, None) => continue,
            };
            match status {
                "same" => summary.same += 1,
                "changed" => summary.changed += 1,
                "missingSource" => summary.missing_source += 1,
                "missingTarget" => summary.missing_target += 1,
                _ => {}
            }
            tables.push(DbStructureTableDiffDto {
                table: name,
                status: status.to_owned(),
                source,
                target,
                changes,
            });
        }
        Ok(DbStructureCompareResultDto {
            source: input
                .source_database
                .clone()
                .unwrap_or_else(|| "source".to_owned()),
            target: input
                .target_database
                .clone()
                .unwrap_or_else(|| "target".to_owned()),
            tables,
            summary,
        })
    }

    pub async fn compare_data(
        &self,
        input: DbDataCompareInput,
    ) -> ToolResult<DbDataCompareResultDto> {
        let source_meta = self
            .table_meta(
                &input.source_session_id,
                input.source_database.clone(),
                &input.source_table,
            )
            .await?;
        let target_meta = self
            .table_meta(
                &input.target_session_id,
                input.target_database.clone(),
                &input.target_table,
            )
            .await?;
        if source_meta.primary_keys.is_empty() {
            return Err(ToolErrorDto::new(
                "dbNoPrimaryKey",
                "Source table has no primary key",
            ));
        }
        if target_meta.primary_keys.is_empty() {
            return Err(ToolErrorDto::new(
                "dbNoPrimaryKey",
                "Target table has no primary key",
            ));
        }
        let limit = input.limit.clamp(1, 5_000);
        let source = self
            .table_data(DbTableDataInput {
                session_id: input.source_session_id.clone(),
                database: input.source_database.clone(),
                table: input.source_table.clone(),
                limit,
                offset: 0,
            })
            .await?;
        let target = self
            .table_data(DbTableDataInput {
                session_id: input.target_session_id.clone(),
                database: input.target_database.clone(),
                table: input.target_table.clone(),
                limit,
                offset: 0,
            })
            .await?;
        let columns = union_columns(&source.columns, &target.columns);
        let source_key_indices = key_indices(&source.columns, &source_meta.primary_keys)?;
        let target_key_indices = key_indices(&target.columns, &source_meta.primary_keys)?;
        let source_map = rows_by_key(&source.rows, &source.columns, &columns, &source_key_indices);
        let target_map = rows_by_key(&target.rows, &target.columns, &columns, &target_key_indices);
        let keys: BTreeSet<String> = source_map
            .keys()
            .chain(target_map.keys())
            .cloned()
            .collect();
        let mut rows = Vec::new();
        let mut summary = DbCompareSummaryDto {
            same: 0,
            changed: 0,
            missing_source: 0,
            missing_target: 0,
        };
        for key in keys {
            let source_row = source_map.get(&key);
            let target_row = target_map.get(&key);
            match (source_row, target_row) {
                (Some(source_row), Some(target_row)) => {
                    let changes = compare_cells(&columns, source_row, target_row);
                    if changes.is_empty() {
                        summary.same += 1;
                    } else {
                        summary.changed += 1;
                        rows.push(DbDataRowDiffDto {
                            key: display_key(source_row, &columns, &source_meta.primary_keys),
                            status: "changed".to_owned(),
                            source: Some(source_row.clone()),
                            target: Some(target_row.clone()),
                            changes,
                        });
                    }
                }
                (Some(source_row), None) => {
                    summary.missing_target += 1;
                    rows.push(DbDataRowDiffDto {
                        key: display_key(source_row, &columns, &source_meta.primary_keys),
                        status: "removed".to_owned(),
                        source: Some(source_row.clone()),
                        target: None,
                        changes: Vec::new(),
                    });
                }
                (None, Some(target_row)) => {
                    summary.missing_source += 1;
                    rows.push(DbDataRowDiffDto {
                        key: display_key(target_row, &columns, &source_meta.primary_keys),
                        status: "added".to_owned(),
                        source: None,
                        target: Some(target_row.clone()),
                        changes: Vec::new(),
                    });
                }
                (None, None) => {}
            }
        }
        Ok(DbDataCompareResultDto {
            source_table: input.source_table,
            target_table: input.target_table,
            columns,
            primary_keys: source_meta.primary_keys,
            rows,
            summary,
            truncated: source.truncated || target.truncated,
        })
    }

    pub async fn export_sql(&self, input: DbExportInput) -> ToolResult<DbExportResultDto> {
        let session = self.session(&input.session_id)?;
        let started = Instant::now();
        match &session.driver {
            DbDriver::MySql(mysql) => {
                let database = input
                    .database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| ToolErrorDto::new("dbDatabaseRequired", "Select a database"))?
                    .to_owned();
                let all_tables = self
                    .tables(&input.session_id, Some(database.clone()))
                    .await?;
                let selected: Vec<String> = all_tables
                    .into_iter()
                    .filter(|table| table.kind == "table")
                    .map(|table| table.name)
                    .filter(|name| input.tables.is_empty() || input.tables.contains(name))
                    .collect();
                if selected.is_empty() {
                    return Err(ToolErrorDto::new("dbExportEmpty", "No tables to export"));
                }
                let mut conn = mysql.conn.lock().await;
                use_database(&mut conn, &database).await?;
                let mut file = tokio::fs::File::create(&input.file_path)
                    .await
                    .map_err(|error| ToolErrorDto::new("fsWriteFailed", error.to_string()))?;
                let mut bytes = 0u64;
                let mut rows = 0u64;
                let header = format!(
                    "-- Modbus Tool SQL export\n-- database: {database}\n-- generated: {}\n\n",
                    now_ms()
                );
                write_bytes(&mut file, header.as_bytes(), &mut bytes).await?;
                for table in &selected {
                    let table_ref = format!("{}.{}", quote_mysql(&database), quote_mysql(table));
                    if input.include_schema {
                        let sql = format!("SHOW CREATE TABLE {table_ref}");
                        let mut result = conn
                            .query_iter(sql)
                            .await
                            .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
                        if let Some(row) = result
                            .next()
                            .await
                            .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
                        {
                            let create: String = row.get(1).unwrap_or_default();
                            let statement =
                                format!("DROP TABLE IF EXISTS {table_ref};\n{create};\n\n");
                            write_bytes(&mut file, statement.as_bytes(), &mut bytes).await?;
                        }
                        let _ = result.drop_result().await;
                    }
                    if input.include_data {
                        let sql = format!("SELECT * FROM {table_ref}");
                        let mut result = conn
                            .query_iter(sql)
                            .await
                            .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
                        let columns: Vec<String> = result
                            .columns_ref()
                            .iter()
                            .map(|column| quote_mysql(&column.name_str()))
                            .collect();
                        let column_list = columns.join(", ");
                        while let Some(row) = result
                            .next()
                            .await
                            .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
                        {
                            let values = (0..row.len())
                                .map(|index| {
                                    mysql_sql_literal(row.as_ref(index), &row.columns_ref()[index])
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            let statement = format!(
                                "INSERT INTO {table_ref} ({column_list}) VALUES ({values});\n"
                            );
                            write_bytes(&mut file, statement.as_bytes(), &mut bytes).await?;
                            rows += 1;
                        }
                    }
                }
                write_bytes(
                    &mut file,
                    b"
SET FOREIGN_KEY_CHECKS=1;
",
                    &mut bytes,
                )
                .await?;
                file.flush()
                    .await
                    .map_err(|error| ToolErrorDto::new("fsWriteFailed", error.to_string()))?;
                Ok(DbExportResultDto {
                    file_path: input.file_path,
                    tables: selected,
                    rows,
                    bytes,
                    elapsed_ms: elapsed(started),
                })
            }
            DbDriver::Sqlite(sqlite) => {
                let conn = sqlite.conn.clone();
                let file_path = input.file_path.clone();
                let tables_filter = input.tables.clone();
                let include_schema = input.include_schema;
                let include_data = input.include_data;
                tokio::task::spawn_blocking(move || {
                    let conn = conn
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    let mut file = std::fs::File::create(&file_path)
                        .map_err(|error| ToolErrorDto::new("fsWriteFailed", error.to_string()))?;
                    let mut bytes = 0u64;
                    let mut rows = 0u64;
                    let header = format!(
                        "-- Modbus Tool SQL export\n-- database: main\n-- generated: {}\n\n",
                        now_ms()
                    );
                    write_std(&mut file, header.as_bytes(), &mut bytes)?;
                    let tables = sqlite_table_names(&conn)?
                        .into_iter()
                        .filter(|name| tables_filter.is_empty() || tables_filter.contains(name))
                        .collect::<Vec<_>>();
                    for table in &tables {
                        let escaped = table.replace('"', "\"\"");
                        if include_schema {
                            let create: Option<String> = conn
                                .query_row(
                                    "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
                                    [table],
                                    |row| row.get(0),
                                )
                                .ok();
                            if let Some(create) = create {
                                let statement = format!(
                                    "DROP TABLE IF EXISTS \"{escaped}\";\n{create};\n\n"
                                );
                                write_std(&mut file, statement.as_bytes(), &mut bytes)?;
                            }
                        }
                        if include_data {
                            let sql = format!("SELECT * FROM \"{escaped}\"");
                            let mut stmt = conn.prepare(&sql).map_err(|error| {
                                ToolErrorDto::new("dbQuery", error.to_string())
                            })?;
                            let columns = stmt
                                .column_names()
                                .map(|name| format!("\"{}\"", name.replace('"', "\"\"")))
                                .collect::<Vec<_>>();
                            let column_list = columns.join(", ");
                            let mut query = stmt.query([]).map_err(|error| {
                                ToolErrorDto::new("dbQuery", error.to_string())
                            })?;
                            while let Some(row) = query.next().map_err(|error| {
                                ToolErrorDto::new("dbQuery", error.to_string())
                            })? {
                                let values = (0..columns.len())
                                    .map(|index| {
                                        row.get_ref(index)
                                            .map(sqlite_sql_literal)
                                            .unwrap_or_else(|_| "NULL".to_owned())
                                    })
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                let statement = format!(
                                    "INSERT INTO \"{escaped}\" ({column_list}) VALUES ({values});\n"
                                );
                                write_std(&mut file, statement.as_bytes(), &mut bytes)?;
                                rows += 1;
                            }
                        }
                    }
                    file.flush()
                        .map_err(|error| ToolErrorDto::new("fsWriteFailed", error.to_string()))?;
                    Ok::<DbExportResultDto, ToolErrorDto>(DbExportResultDto {
                        file_path,
                        tables,
                        rows,
                        bytes,
                        elapsed_ms: elapsed(started),
                    })
                })
                .await
                .map_err(|error| ToolErrorDto::new("dbExport", error.to_string()))?
            }
        }
    }

    pub async fn import_sql(&self, input: DbImportInput) -> ToolResult<DbImportResultDto> {
        let metadata = tokio::fs::metadata(&input.file_path)
            .await
            .map_err(|error| ToolErrorDto::new("fsReadFailed", error.to_string()))?;
        if metadata.len() > 100 * 1024 * 1024 {
            return Err(ToolErrorDto::new(
                "dbImportTooLarge",
                "SQL file exceeds the 100 MB limit",
            ));
        }
        let bytes = tokio::fs::read(&input.file_path)
            .await
            .map_err(|error| ToolErrorDto::new("fsReadFailed", error.to_string()))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let statements = split_sql_statements(&text, true);
        if statements.is_empty() {
            return Err(ToolErrorDto::new(
                "dbImportEmpty",
                "No SQL statements found",
            ));
        }
        let session = self.session(&input.session_id)?;
        let started = Instant::now();
        let mut executed = 0u64;
        let mut failed = 0u64;
        let mut errors = Vec::new();
        match &session.driver {
            DbDriver::MySql(mysql) => {
                let mut conn = mysql.conn.lock().await;
                if let Some(database) = input
                    .database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    use_database(&mut conn, database).await?;
                }
                for statement in statements {
                    match conn.query_drop(statement).await {
                        Ok(()) => executed += 1,
                        Err(error) => {
                            failed += 1;
                            if errors.len() < 20 {
                                errors.push(error.to_string());
                            }
                            if input.stop_on_error {
                                break;
                            }
                        }
                    }
                }
            }
            DbDriver::Sqlite(sqlite) => {
                let conn = sqlite.conn.clone();
                let stop_on_error = input.stop_on_error;
                let result = tokio::task::spawn_blocking(move || {
                    let conn = conn.lock().unwrap_or_else(|poison| poison.into_inner());
                    let mut executed = 0u64;
                    let mut failed = 0u64;
                    let mut errors = Vec::new();
                    for statement in statements {
                        match conn.execute_batch(&statement) {
                            Ok(()) => executed += 1,
                            Err(error) => {
                                failed += 1;
                                if errors.len() < 20 {
                                    errors.push(error.to_string());
                                }
                                if stop_on_error {
                                    break;
                                }
                            }
                        }
                    }
                    (executed, failed, errors)
                })
                .await
                .map_err(|error| ToolErrorDto::new("dbImport", error.to_string()))?;
                executed = result.0;
                failed = result.1;
                errors = result.2;
            }
        }
        Ok(DbImportResultDto {
            executed,
            failed,
            errors,
            elapsed_ms: elapsed(started),
        })
    }

    fn session(&self, session_id: &str) -> ToolResult<Arc<DbRuntime>> {
        self.sessions
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(session_id)
            .cloned()
            .ok_or_else(|| {
                ToolErrorDto::new("dbSessionMissing", "Database session is not connected")
            })
    }
}

async fn use_database(conn: &mut Conn, database: &str) -> ToolResult<()> {
    conn.query_drop(format!("USE {}", quote_mysql(database)))
        .await
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))
}

async fn mysql_query(
    conn: &mut Conn,
    sql: &str,
    max_rows: u32,
    started: Instant,
) -> ToolResult<DbQueryResultDto> {
    let mut result = conn
        .query_iter(sql)
        .await
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
    let columns: Vec<DbColumnMetaDto> = result.columns_ref().iter().map(column_meta).collect();
    let kind = statement_kind(sql);
    if columns.is_empty() {
        let affected = result.affected_rows();
        let last_insert_id = result.last_insert_id();
        return Ok(DbQueryResultDto {
            columns,
            rows: Vec::new(),
            rows_affected: affected,
            last_insert_id,
            elapsed_ms: elapsed(started),
            truncated: false,
            statement_kind: kind,
            total_rows: None,
        });
    }
    let mut rows = Vec::new();
    let mut truncated = false;
    while let Some(row) = result
        .next()
        .await
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
    {
        if rows.len() >= max_rows as usize {
            truncated = true;
            break;
        }
        rows.push(mysql_row(&row));
    }
    if truncated {
        result
            .drop_result()
            .await
            .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
    }
    Ok(DbQueryResultDto {
        columns,
        rows,
        rows_affected: 0,
        last_insert_id: None,
        elapsed_ms: elapsed(started),
        truncated,
        statement_kind: kind,
        total_rows: None,
    })
}

fn mysql_row(row: &Row) -> Vec<DbCellDto> {
    let columns = row.columns_ref();
    (0..row.len())
        .map(|index| {
            let column = &columns[index];
            row.as_ref(index)
                .map(|value| mysql_cell(value, column))
                .unwrap_or(DbCellDto {
                    text: None,
                    kind: "null".to_owned(),
                })
        })
        .collect()
}

fn mysql_cell(value: &MyValue, column: &Column) -> DbCellDto {
    match value {
        MyValue::NULL => DbCellDto {
            text: None,
            kind: "null".to_owned(),
        },
        MyValue::Int(value) => DbCellDto {
            text: Some(value.to_string()),
            kind: "int".to_owned(),
        },
        MyValue::UInt(value) => DbCellDto {
            text: Some(value.to_string()),
            kind: "int".to_owned(),
        },
        MyValue::Float(value) => DbCellDto {
            text: Some(value.to_string()),
            kind: "float".to_owned(),
        },
        MyValue::Double(value) => DbCellDto {
            text: Some(value.to_string()),
            kind: "float".to_owned(),
        },
        MyValue::Date(year, month, day, hour, minute, second, micros) => DbCellDto {
            text: Some(format!(
                "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}{}",
                if *micros > 0 {
                    format!(".{micros:06}")
                } else {
                    String::new()
                }
            )),
            kind: "datetime".to_owned(),
        },
        MyValue::Time(negative, days, hours, minutes, seconds, micros) => DbCellDto {
            text: Some(format!(
                "{}{days:02} {hours:02}:{minutes:02}:{seconds:02}{}",
                if *negative { "-" } else { "" },
                if *micros > 0 {
                    format!(".{micros:06}")
                } else {
                    String::new()
                }
            )),
            kind: "time".to_owned(),
        },
        MyValue::Bytes(bytes) => {
            let kind = mysql_bytes_kind(column);
            if kind == "bytes" {
                DbCellDto {
                    text: Some(hex::encode_upper(bytes)),
                    kind,
                }
            } else {
                DbCellDto {
                    text: Some(truncate_text(String::from_utf8_lossy(bytes).into_owned())),
                    kind,
                }
            }
        }
    }
}

fn mysql_bytes_kind(column: &Column) -> String {
    match column.column_type() {
        ColumnType::MYSQL_TYPE_TINY
        | ColumnType::MYSQL_TYPE_SHORT
        | ColumnType::MYSQL_TYPE_LONG
        | ColumnType::MYSQL_TYPE_INT24
        | ColumnType::MYSQL_TYPE_LONGLONG
        | ColumnType::MYSQL_TYPE_YEAR => "int".to_owned(),
        ColumnType::MYSQL_TYPE_FLOAT | ColumnType::MYSQL_TYPE_DOUBLE => "float".to_owned(),
        ColumnType::MYSQL_TYPE_DECIMAL | ColumnType::MYSQL_TYPE_NEWDECIMAL => "decimal".to_owned(),
        ColumnType::MYSQL_TYPE_DATE
        | ColumnType::MYSQL_TYPE_DATETIME
        | ColumnType::MYSQL_TYPE_DATETIME2
        | ColumnType::MYSQL_TYPE_TIMESTAMP
        | ColumnType::MYSQL_TYPE_TIMESTAMP2
        | ColumnType::MYSQL_TYPE_NEWDATE => "datetime".to_owned(),
        ColumnType::MYSQL_TYPE_TIME | ColumnType::MYSQL_TYPE_TIME2 => "time".to_owned(),
        ColumnType::MYSQL_TYPE_JSON => "json".to_owned(),
        ColumnType::MYSQL_TYPE_BLOB
        | ColumnType::MYSQL_TYPE_TINY_BLOB
        | ColumnType::MYSQL_TYPE_MEDIUM_BLOB
        | ColumnType::MYSQL_TYPE_LONG_BLOB
        | ColumnType::MYSQL_TYPE_BIT
        | ColumnType::MYSQL_TYPE_GEOMETRY => "bytes".to_owned(),
        _ if column
            .flags()
            .contains(mysql_async::consts::ColumnFlags::BINARY_FLAG) =>
        {
            "bytes".to_owned()
        }
        _ => "text".to_owned(),
    }
}

fn column_meta(column: &Column) -> DbColumnMetaDto {
    let data_type = format!("{:?}", column.column_type())
        .trim_start_matches("MYSQL_TYPE_")
        .to_ascii_lowercase();
    DbColumnMetaDto {
        name: column.name_str().into_owned(),
        data_type,
    }
}

fn sqlite_query(
    conn: &Connection,
    sql: &str,
    max_rows: u32,
    started: Instant,
) -> ToolResult<DbQueryResultDto> {
    let mut stmt = conn
        .prepare(sql)
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
    let column_count = stmt.column_count();
    let kind = statement_kind(sql);
    if column_count == 0 {
        let affected = stmt
            .execute([])
            .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
        return Ok(DbQueryResultDto {
            columns: Vec::new(),
            rows: Vec::new(),
            rows_affected: affected as u64,
            last_insert_id: Some(conn.last_insert_rowid() as u64),
            elapsed_ms: elapsed(started),
            truncated: false,
            statement_kind: kind,
            total_rows: None,
        });
    }
    let columns: Vec<DbColumnMetaDto> = stmt
        .columns()
        .map(|column| DbColumnMetaDto {
            name: column.name().to_owned(),
            data_type: column
                .decl_type()
                .map(str::to_owned)
                .unwrap_or_else(|| "ANY".to_owned()),
        })
        .collect();
    let mut rows = Vec::new();
    let mut truncated = false;
    let mut query = stmt
        .query([])
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
    while let Some(row) = query
        .next()
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
    {
        if rows.len() >= max_rows as usize {
            truncated = true;
            break;
        }
        rows.push(
            (0..column_count)
                .map(|index| sqlite_cell(row.get_ref(index)))
                .collect::<ToolResult<Vec<_>>>()?,
        );
    }
    Ok(DbQueryResultDto {
        columns,
        rows,
        rows_affected: 0,
        last_insert_id: None,
        elapsed_ms: elapsed(started),
        truncated,
        statement_kind: kind,
        total_rows: None,
    })
}

fn sqlite_cell(value: rusqlite::Result<ValueRef<'_>>) -> ToolResult<DbCellDto> {
    let value = value.map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
    Ok(match value {
        ValueRef::Null => DbCellDto {
            text: None,
            kind: "null".to_owned(),
        },
        ValueRef::Integer(value) => DbCellDto {
            text: Some(value.to_string()),
            kind: "int".to_owned(),
        },
        ValueRef::Real(value) => DbCellDto {
            text: Some(value.to_string()),
            kind: "float".to_owned(),
        },
        ValueRef::Text(bytes) => DbCellDto {
            text: Some(truncate_text(String::from_utf8_lossy(bytes).into_owned())),
            kind: "text".to_owned(),
        },
        ValueRef::Blob(bytes) => DbCellDto {
            text: Some(hex::encode_upper(bytes)),
            kind: "bytes".to_owned(),
        },
    })
}

fn statement_kind(sql: &str) -> String {
    let first = sql
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match first.as_str() {
        "select" | "show" | "describe" | "desc" | "explain" | "pragma" | "with" => {
            "select".to_owned()
        }
        "insert" | "update" | "delete" | "replace" | "create" | "drop" | "alter" | "truncate" => {
            "write".to_owned()
        }
        _ => "other".to_owned(),
    }
}

fn quote_mysql(identifier: &str) -> String {
    format!("`{}`", identifier.replace('`', "``"))
}

fn quote_sqlite(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

/// Validates an optional SQL keyword such as a charset or collation name so it
/// can be interpolated into DDL safely.
fn sanitize_sql_keyword(value: Option<&str>, field: &str) -> ToolResult<Option<String>> {
    let Some(trimmed) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if trimmed
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        Ok(Some(trimmed.to_owned()))
    } else {
        Err(ToolErrorDto::new(
            "dbInvalidOption",
            format!("Invalid {field}: {trimmed}"),
        ))
    }
}

fn collect_primary_values<'a>(
    keys: &[String],
    values: &'a [DbUpdateValueInput],
) -> ToolResult<Vec<&'a DbUpdateValueInput>> {
    let mut collected = Vec::with_capacity(keys.len());
    for key in keys {
        let value = values
            .iter()
            .find(|value| value.column == *key)
            .ok_or_else(|| {
                ToolErrorDto::new(
                    "dbMissingPrimaryKey",
                    format!("Missing primary key value for {key}"),
                )
            })?;
        if value.value.is_none() {
            return Err(ToolErrorDto::new(
                "dbMissingPrimaryKey",
                "Primary key values cannot be NULL",
            ));
        }
        collected.push(value);
    }
    Ok(collected)
}

fn truncate_text(value: String) -> String {
    if value.len() <= MAX_CELL_TEXT {
        return value;
    }
    let mut end = MAX_CELL_TEXT.min(value.len());
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    let mut truncated = value;
    truncated.truncate(end);
    truncated.push('…');
    truncated
}

fn elapsed(started: Instant) -> f64 {
    (started.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

async fn mysql_table_meta(
    conn: &mut Conn,
    database: &str,
    table: &str,
) -> ToolResult<Vec<DbColumnDefDto>> {
    let sql = format!(
        "SHOW FULL COLUMNS FROM {}.{}",
        quote_mysql(database),
        quote_mysql(table)
    );
    let mut result = conn
        .query_iter(sql)
        .await
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
    let mut columns = Vec::new();
    while let Some(row) = result
        .next()
        .await
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
    {
        columns.push(DbColumnDefDto {
            name: row.get::<String, _>(0).unwrap_or_default(),
            data_type: row.get::<String, _>(1).unwrap_or_default(),
            nullable: row
                .get::<String, _>(3)
                .map(|value| value.eq_ignore_ascii_case("YES"))
                .unwrap_or(false),
            primary_key: row
                .get::<String, _>(4)
                .map(|value| value.eq_ignore_ascii_case("PRI"))
                .unwrap_or(false),
            default_value: row.get::<Option<String>, _>(5).flatten(),
            extra: row.get::<Option<String>, _>(6).flatten(),
        });
    }
    Ok(columns)
}

fn sqlite_table_meta(conn: &Connection, table: &str) -> ToolResult<DbTableMetaDto> {
    let escaped = table.replace('"', "\"\"");
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info(\"{escaped}\")"))
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
    let mut rows = stmt
        .query([])
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
    let mut columns = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
    {
        let data_type: String = row.get(2).unwrap_or_default();
        let not_null: i64 = row.get(3).unwrap_or(0);
        let primary: i64 = row.get(5).unwrap_or(0);
        let default_value = row.get_ref(4).ok().and_then(sqlite_default_text);
        columns.push(DbColumnDefDto {
            name: row.get::<_, String>(1).unwrap_or_default(),
            data_type: if data_type.is_empty() {
                "ANY".to_owned()
            } else {
                data_type
            },
            nullable: not_null == 0,
            primary_key: primary > 0,
            default_value,
            extra: None,
        });
    }
    let primary_keys = columns
        .iter()
        .filter(|column| column.primary_key)
        .map(|column| column.name.clone())
        .collect();
    Ok(DbTableMetaDto {
        database: None,
        table: table.to_owned(),
        columns,
        primary_keys,
    })
}

fn sqlite_default_text(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Null => None,
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(value.to_string()),
        ValueRef::Text(value) => Some(String::from_utf8_lossy(value).into_owned()),
        ValueRef::Blob(value) => Some(hex::encode_upper(value)),
    }
}

fn mysql_value(value: Option<&str>) -> MyValue {
    match value {
        Some(text) => MyValue::Bytes(text.as_bytes().to_vec()),
        None => MyValue::NULL,
    }
}

fn sqlite_value(value: Option<&str>) -> SqlValue {
    match value {
        Some(text) => SqlValue::Text(text.to_owned()),
        None => SqlValue::Null,
    }
}

fn compare_columns(source: &[DbColumnDefDto], target: &[DbColumnDefDto]) -> Vec<String> {
    let source_map: BTreeMap<&str, &DbColumnDefDto> = source
        .iter()
        .map(|column| (column.name.as_str(), column))
        .collect();
    let target_map: BTreeMap<&str, &DbColumnDefDto> = target
        .iter()
        .map(|column| (column.name.as_str(), column))
        .collect();
    let names: BTreeSet<&str> = source_map
        .keys()
        .chain(target_map.keys())
        .copied()
        .collect();
    let mut changes = Vec::new();
    for name in names {
        match (source_map.get(name), target_map.get(name)) {
            (Some(_), None) => changes.push(format!("{name}: only in source")),
            (None, Some(_)) => changes.push(format!("{name}: only in target")),
            (Some(source), Some(target)) => {
                if source.data_type != target.data_type {
                    changes.push(format!(
                        "{name}: type {} -> {}",
                        source.data_type, target.data_type
                    ));
                }
                if source.nullable != target.nullable {
                    changes.push(format!(
                        "{name}: nullable {} -> {}",
                        source.nullable, target.nullable
                    ));
                }
                if source.primary_key != target.primary_key {
                    changes.push(format!(
                        "{name}: primary key {} -> {}",
                        source.primary_key, target.primary_key
                    ));
                }
                if source.default_value != target.default_value {
                    changes.push(format!(
                        "{name}: default {:?} -> {:?}",
                        source.default_value, target.default_value
                    ));
                }
                if source.extra != target.extra {
                    changes.push(format!(
                        "{name}: extra {:?} -> {:?}",
                        source.extra, target.extra
                    ));
                }
            }
            (None, None) => {}
        }
    }
    changes
}

fn union_columns(source: &[DbColumnMetaDto], target: &[DbColumnMetaDto]) -> Vec<String> {
    let mut names: Vec<String> = source.iter().map(|column| column.name.clone()).collect();
    for column in target {
        if !names.iter().any(|name| name == &column.name) {
            names.push(column.name.clone());
        }
    }
    names
}

fn key_indices(columns: &[DbColumnMetaDto], keys: &[String]) -> ToolResult<Vec<usize>> {
    keys.iter()
        .map(|key| {
            columns
                .iter()
                .position(|column| &column.name == key)
                .ok_or_else(|| {
                    ToolErrorDto::new("dbCompareColumnMissing", format!("Missing column {key}"))
                })
        })
        .collect()
}

fn rows_by_key(
    rows: &[Vec<DbCellDto>],
    columns: &[DbColumnMetaDto],
    union: &[String],
    key_indices: &[usize],
) -> BTreeMap<String, Vec<DbCellDto>> {
    let index_by_name: BTreeMap<&str, usize> = columns
        .iter()
        .enumerate()
        .map(|(index, column)| (column.name.as_str(), index))
        .collect();
    let mut map = BTreeMap::new();
    for row in rows {
        let key = key_indices
            .iter()
            .map(|index| {
                row.get(*index)
                    .and_then(|cell| cell.text.clone())
                    .unwrap_or_else(|| "NULL".to_owned())
            })
            .collect::<Vec<_>>()
            .join("\u{1f}");
        let normalized = union
            .iter()
            .map(|name| {
                index_by_name
                    .get(name.as_str())
                    .and_then(|index| row.get(*index).cloned())
                    .unwrap_or(DbCellDto {
                        text: None,
                        kind: "null".to_owned(),
                    })
            })
            .collect();
        map.insert(key, normalized);
    }
    map
}

fn compare_cells(
    columns: &[String],
    source: &[DbCellDto],
    target: &[DbCellDto],
) -> Vec<DbCellChangeDto> {
    let mut changes = Vec::new();
    for (index, name) in columns.iter().enumerate() {
        let source_cell = source.get(index).cloned().unwrap_or(DbCellDto {
            text: None,
            kind: "null".to_owned(),
        });
        let target_cell = target.get(index).cloned().unwrap_or(DbCellDto {
            text: None,
            kind: "null".to_owned(),
        });
        if source_cell.text != target_cell.text {
            changes.push(DbCellChangeDto {
                column: name.clone(),
                source: source_cell,
                target: target_cell,
            });
        }
    }
    changes
}

fn display_key(row: &[DbCellDto], columns: &[String], keys: &[String]) -> String {
    keys.iter()
        .map(|key| {
            columns
                .iter()
                .position(|column| column == key)
                .and_then(|index| row.get(index))
                .and_then(|cell| cell.text.clone())
                .unwrap_or_else(|| "NULL".to_owned())
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

async fn write_bytes(file: &mut tokio::fs::File, data: &[u8], bytes: &mut u64) -> ToolResult<()> {
    file.write_all(data)
        .await
        .map_err(|error| ToolErrorDto::new("fsWriteFailed", error.to_string()))?;
    *bytes += data.len() as u64;
    Ok(())
}

fn write_std(file: &mut std::fs::File, data: &[u8], bytes: &mut u64) -> ToolResult<()> {
    file.write_all(data)
        .map_err(|error| ToolErrorDto::new("fsWriteFailed", error.to_string()))?;
    *bytes += data.len() as u64;
    Ok(())
}

fn sqlite_table_names(conn: &Connection) -> ToolResult<Vec<String>> {
    let mut stmt = conn
        .prepare(
            "SELECT name FROM sqlite_master \
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
    let mut rows = stmt
        .query([])
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?;
    let mut names = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
    {
        names.push(row.get::<_, String>(0).unwrap_or_default());
    }
    Ok(names)
}

fn quote_sql_string(value: &str, mysql: bool) -> String {
    let escaped = if mysql {
        value.replace('\\', "\\\\").replace('\'', "''")
    } else {
        value.replace('\'', "''")
    };
    format!("'{escaped}'")
}

fn mysql_sql_literal(value: Option<&MyValue>, column: &Column) -> String {
    match value {
        None | Some(MyValue::NULL) => "NULL".to_owned(),
        Some(MyValue::Int(value)) => value.to_string(),
        Some(MyValue::UInt(value)) => value.to_string(),
        Some(MyValue::Float(value)) => value.to_string(),
        Some(MyValue::Double(value)) => value.to_string(),
        Some(MyValue::Date(year, month, day, hour, minute, second, micros)) => quote_sql_string(
            &format!(
                "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}{}",
                if *micros > 0 {
                    format!(".{micros:06}")
                } else {
                    String::new()
                }
            ),
            true,
        ),
        Some(MyValue::Time(negative, days, hours, minutes, seconds, micros)) => quote_sql_string(
            &format!(
                "{}{days:02} {hours:02}:{minutes:02}:{seconds:02}{}",
                if *negative { "-" } else { "" },
                if *micros > 0 {
                    format!(".{micros:06}")
                } else {
                    String::new()
                }
            ),
            true,
        ),
        Some(MyValue::Bytes(bytes)) => {
            if mysql_bytes_kind(column) == "bytes" {
                format!("X'{}'", hex::encode_upper(bytes))
            } else {
                quote_sql_string(&String::from_utf8_lossy(bytes), true)
            }
        }
    }
}

fn sqlite_sql_literal(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => "NULL".to_owned(),
        ValueRef::Integer(value) => value.to_string(),
        ValueRef::Real(value) => value.to_string(),
        ValueRef::Text(value) => quote_sql_string(&String::from_utf8_lossy(value), false),
        ValueRef::Blob(value) => format!("X'{}'", hex::encode_upper(value)),
    }
}

fn split_sql_statements(sql: &str, mysql: bool) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let mut chars = sql.chars().peekable();
    let mut quote: Option<char> = None;
    let mut line_comment = false;
    let mut block_comment = false;
    while let Some(character) = chars.next() {
        if line_comment {
            if character == '\n' {
                line_comment = false;
                current.push('\n');
            }
            continue;
        }
        if block_comment {
            if character == '*' && chars.peek() == Some(&'/') {
                chars.next();
                block_comment = false;
            }
            continue;
        }
        if let Some(active_quote) = quote {
            current.push(character);
            if mysql && character == '\\' && active_quote != '`' {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            } else if character == active_quote {
                quote = None;
            }
            continue;
        }
        if character == '\'' || character == '"' || character == '`' {
            quote = Some(character);
            current.push(character);
            continue;
        }
        if character == '-' && chars.peek() == Some(&'-') {
            chars.next();
            line_comment = true;
            continue;
        }
        if mysql && character == '#' {
            line_comment = true;
            continue;
        }
        if character == '/' && chars.peek() == Some(&'*') {
            chars.next();
            block_comment = true;
            continue;
        }
        if character == ';' {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                statements.push(trimmed.to_owned());
            }
            current.clear();
            continue;
        }
        current.push(character);
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        statements.push(trimmed.to_owned());
    }
    statements
}

#[cfg(test)]
mod tests {
    use super::super::model::DbUpdateValueInput;
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn quotes_mysql_identifiers() {
        assert_eq!(quote_mysql("users"), "`users`");
        assert_eq!(quote_mysql("we`ird"), "`we``ird`");
    }

    #[test]
    fn detects_statement_kinds() {
        assert_eq!(statement_kind("SELECT 1"), "select");
        assert_eq!(
            statement_kind("  with x as (select 1) select * from x"),
            "select"
        );
        assert_eq!(statement_kind("update t set a=1"), "write");
        assert_eq!(statement_kind("call proc()"), "other");
    }

    #[tokio::test]
    #[ignore = "requires MT_TEST_MYSQL_HOST, MT_TEST_MYSQL_USER and MT_TEST_MYSQL_PASSWORD"]
    async fn mysql_smoke_from_env() {
        let host = std::env::var("MT_TEST_MYSQL_HOST").expect("MT_TEST_MYSQL_HOST");
        let username = std::env::var("MT_TEST_MYSQL_USER").expect("MT_TEST_MYSQL_USER");
        let password = std::env::var("MT_TEST_MYSQL_PASSWORD").unwrap_or_default();
        let port = std::env::var("MT_TEST_MYSQL_PORT")
            .ok()
            .and_then(|value| value.parse::<u16>().ok())
            .unwrap_or(3306);
        let manager = DatabaseManager::new();
        let state = manager
            .connect(DbConnectInput {
                engine: "mysql".to_owned(),
                name: None,
                host,
                port,
                username,
                password: Some(password),
                database: String::new(),
                file_path: String::new(),
                create: false,
                tls: false,
                timeout_ms: 30_000,
            })
            .await
            .expect("mysql connect");
        let databases = manager
            .databases(&state.session_id)
            .await
            .expect("databases");
        assert!(!databases.is_empty(), "SHOW DATABASES returned no rows");
        let query = manager
            .query(DbQueryInput {
                session_id: state.session_id.clone(),
                database: None,
                sql: "SELECT VERSION() AS version, 1 AS counter, NULL AS empty_value".to_owned(),
                max_rows: 10,
                timeout_ms: 10_000,
            })
            .await
            .expect("version query");
        assert_eq!(query.columns.len(), 3);
        assert_eq!(query.rows.len(), 1);
        assert_eq!(query.rows[0][1].kind, "int");
        assert_eq!(query.rows[0][2].kind, "null");

        let system = ["information_schema", "mysql", "performance_schema", "sys"];
        if let Some(database) = databases
            .iter()
            .find(|database| !system.contains(&database.name.as_str()))
        {
            let tables = manager
                .tables(&state.session_id, Some(database.name.clone()))
                .await
                .expect("tables");
            if let Some(table) = tables.first() {
                let data = manager
                    .table_data(DbTableDataInput {
                        session_id: state.session_id.clone(),
                        database: Some(database.name.clone()),
                        table: table.name.clone(),
                        limit: 1,
                        offset: 0,
                    })
                    .await
                    .expect("table data");
                assert!(!data.columns.is_empty());
            }
        }
        assert!(manager.disconnect(&state.session_id).await);
    }

    #[tokio::test]
    async fn sqlite_edits_exports_imports_and_compares() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source_path = dir.path().join("source.db");
        let target_path = dir.path().join("target.db");
        {
            let conn = Connection::open(&source_path).expect("source");
            conn.execute_batch(
                "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT, price REAL);
                 INSERT INTO items VALUES (1, 'alpha', 1.5);
                 INSERT INTO items VALUES (2, 'beta', 2.5);",
            )
            .expect("seed source");
        }
        {
            let conn = Connection::open(&target_path).expect("target");
            conn.execute_batch(
                "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT, price REAL, note TEXT);
                 INSERT INTO items VALUES (1, 'alpha', 1.5, 'same');
                 INSERT INTO items VALUES (3, 'gamma', 3.5, 'target');",
            )
            .expect("seed target");
        }
        let manager = DatabaseManager::new();
        let source = manager
            .connect(DbConnectInput {
                engine: "sqlite".to_owned(),
                name: None,
                host: String::new(),
                port: 0,
                username: String::new(),
                password: None,
                database: String::new(),
                file_path: source_path.to_string_lossy().into_owned(),
                create: false,
                tls: false,
                timeout_ms: 5000,
            })
            .await
            .expect("connect source");
        let target = manager
            .connect(DbConnectInput {
                engine: "sqlite".to_owned(),
                name: None,
                host: String::new(),
                port: 0,
                username: String::new(),
                password: None,
                database: String::new(),
                file_path: target_path.to_string_lossy().into_owned(),
                create: false,
                tls: false,
                timeout_ms: 5000,
            })
            .await
            .expect("connect target");

        let meta = manager
            .table_meta(&source.session_id, Some("main".to_owned()), "items")
            .await
            .expect("meta");
        assert_eq!(meta.primary_keys, vec!["id".to_owned()]);

        let updated = manager
            .update_row(DbUpdateRowInput {
                session_id: source.session_id.clone(),
                database: Some("main".to_owned()),
                table: "items".to_owned(),
                primary_keys: vec![DbUpdateValueInput {
                    column: "id".to_owned(),
                    value: Some("1".to_owned()),
                }],
                changes: vec![DbUpdateValueInput {
                    column: "name".to_owned(),
                    value: Some("alpha-edited".to_owned()),
                }],
            })
            .await
            .expect("update");
        assert_eq!(updated.rows_affected, 1);
        let data = manager
            .table_data(DbTableDataInput {
                session_id: source.session_id.clone(),
                database: Some("main".to_owned()),
                table: "items".to_owned(),
                limit: 10,
                offset: 0,
            })
            .await
            .expect("data");
        assert_eq!(data.rows[0][1].text.as_deref(), Some("alpha-edited"));
        assert_eq!(data.total_rows, Some(2));

        let export_path = dir.path().join("dump.sql");
        let exported = manager
            .export_sql(DbExportInput {
                session_id: source.session_id.clone(),
                database: Some("main".to_owned()),
                tables: Vec::new(),
                include_schema: true,
                include_data: true,
                file_path: export_path.to_string_lossy().into_owned(),
            })
            .await
            .expect("export");
        assert!(exported.rows >= 2);
        let dump = std::fs::read_to_string(&export_path).expect("dump");
        assert!(dump.contains("CREATE TABLE"));
        assert!(dump.contains("INSERT INTO"));

        let import_path = dir.path().join("import.sql");
        std::fs::write(
            &import_path,
            "CREATE TABLE imported (id INTEGER PRIMARY KEY, value TEXT);
INSERT INTO imported VALUES (1, 'x');
",
        )
        .expect("write import");
        let imported = manager
            .import_sql(DbImportInput {
                session_id: target.session_id.clone(),
                database: Some("main".to_owned()),
                file_path: import_path.to_string_lossy().into_owned(),
                stop_on_error: true,
            })
            .await
            .expect("import");
        assert_eq!(imported.executed, 2);
        assert_eq!(imported.failed, 0);

        let structure = manager
            .compare_structure(DbCompareInput {
                source_session_id: source.session_id.clone(),
                source_database: Some("main".to_owned()),
                target_session_id: target.session_id.clone(),
                target_database: Some("main".to_owned()),
            })
            .await
            .expect("structure");
        assert!(structure.summary.changed >= 1);
        assert!(structure.summary.missing_source >= 1);

        let compared = manager
            .compare_data(DbDataCompareInput {
                source_session_id: source.session_id.clone(),
                source_database: Some("main".to_owned()),
                source_table: "items".to_owned(),
                target_session_id: target.session_id.clone(),
                target_database: Some("main".to_owned()),
                target_table: "items".to_owned(),
                limit: 100,
            })
            .await
            .expect("compare data");
        assert_eq!(compared.summary.changed, 1);
        assert_eq!(compared.summary.missing_source, 1);
        assert_eq!(compared.summary.missing_target, 1);
    }

    #[tokio::test]
    async fn connects_lists_and_queries_sqlite() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("demo.db");
        {
            let conn = Connection::open(&path).expect("sqlite");
            conn.execute_batch(
                "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT, price REAL, note TEXT);
                 INSERT INTO items VALUES (1, 'alpha', 1.5, NULL);
                 INSERT INTO items VALUES (2, 'beta', 2.5, 'ok');",
            )
            .expect("seed");
        }
        let manager = DatabaseManager::new();
        let state = manager
            .connect(DbConnectInput {
                engine: "sqlite".to_owned(),
                name: None,
                host: String::new(),
                port: 0,
                username: String::new(),
                password: None,
                database: String::new(),
                file_path: path.to_string_lossy().into_owned(),
                create: false,
                tls: false,
                timeout_ms: 5000,
            })
            .await
            .expect("connect");
        let databases = manager
            .databases(&state.session_id)
            .await
            .expect("databases");
        assert_eq!(databases[0].name, "main");
        let tables = manager
            .tables(&state.session_id, Some("main".to_owned()))
            .await
            .expect("tables");
        assert_eq!(tables[0].name, "items");
        let data = manager
            .table_data(DbTableDataInput {
                session_id: state.session_id.clone(),
                database: Some("main".to_owned()),
                table: "items".to_owned(),
                limit: 100,
                offset: 0,
            })
            .await
            .expect("data");
        assert_eq!(data.rows.len(), 2);
        assert_eq!(data.columns[0].data_type.to_uppercase(), "INTEGER");
        let query = manager
            .query(DbQueryInput {
                session_id: state.session_id.clone(),
                database: None,
                sql: "SELECT 40 + 2 AS answer".to_owned(),
                max_rows: 10,
                timeout_ms: 5000,
            })
            .await
            .expect("query");
        assert_eq!(query.rows[0][0].text.as_deref(), Some("42"));
        assert!(manager.disconnect(&state.session_id).await);
    }

    #[test]
    fn sqlite_queries_return_typed_cells() {
        let conn = Connection::open_in_memory().expect("sqlite");
        conn.execute_batch(
            "CREATE TABLE demo (id INTEGER, name TEXT, score REAL, data BLOB, note TEXT);
             INSERT INTO demo VALUES (1, 'alpha', 1.5, X'4142', NULL);",
        )
        .expect("seed");
        let result = sqlite_query(
            &conn,
            "SELECT id, name, score, data, note FROM demo",
            100,
            Instant::now(),
        )
        .expect("query");
        assert_eq!(result.columns.len(), 5);
        assert_eq!(result.columns[0].data_type.to_uppercase(), "INTEGER");
        assert_eq!(result.rows[0][0].kind, "int");
        assert_eq!(result.rows[0][1].text.as_deref(), Some("alpha"));
        assert_eq!(result.rows[0][2].kind, "float");
        assert_eq!(result.rows[0][3].text.as_deref(), Some("4142"));
        assert_eq!(result.rows[0][4].kind, "null");
    }

    #[test]
    fn sanitizes_sql_keywords() {
        assert_eq!(
            sanitize_sql_keyword(Some(" utf8mb4 "), "charset").expect("valid"),
            Some("utf8mb4".to_owned())
        );
        assert_eq!(
            sanitize_sql_keyword(Some("   "), "charset").expect("empty"),
            None
        );
        assert!(sanitize_sql_keyword(Some("utf8; DROP TABLE x"), "charset").is_err());
    }

    #[tokio::test]
    async fn sqlite_insert_and_delete_rows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rows.db");
        {
            let conn = Connection::open(&path).expect("seed db");
            conn.execute_batch(
                "CREATE TABLE items (
                    id INTEGER PRIMARY KEY,
                    name TEXT NOT NULL,
                    note TEXT DEFAULT 'n/a'
                 );",
            )
            .expect("schema");
        }
        let manager = DatabaseManager::new();
        let state = manager
            .connect(DbConnectInput {
                engine: "sqlite".to_owned(),
                name: None,
                host: String::new(),
                port: 0,
                username: String::new(),
                password: None,
                database: String::new(),
                file_path: path.to_string_lossy().into_owned(),
                create: false,
                tls: false,
                timeout_ms: 5000,
            })
            .await
            .expect("connect");

        let inserted = manager
            .insert_row(DbInsertRowInput {
                session_id: state.session_id.clone(),
                database: Some("main".to_owned()),
                table: "items".to_owned(),
                values: vec![
                    DbUpdateValueInput {
                        column: "name".to_owned(),
                        value: Some("alpha".to_owned()),
                    },
                    DbUpdateValueInput {
                        column: "note".to_owned(),
                        value: None,
                    },
                ],
            })
            .await
            .expect("insert with values");
        assert_eq!(inserted.rows_affected, 1);
        assert_eq!(inserted.last_insert_id, Some(1));

        // No values => DEFAULT VALUES (note default applies, name NOT NULL fails).
        let missing_required = manager
            .insert_row(DbInsertRowInput {
                session_id: state.session_id.clone(),
                database: None,
                table: "items".to_owned(),
                values: vec![],
            })
            .await;
        assert!(missing_required.is_err());

        let default_row = manager
            .insert_row(DbInsertRowInput {
                session_id: state.session_id.clone(),
                database: None,
                table: "items".to_owned(),
                values: vec![DbUpdateValueInput {
                    column: "name".to_owned(),
                    value: Some("beta".to_owned()),
                }],
            })
            .await
            .expect("insert with default");
        assert_eq!(default_row.last_insert_id, Some(2));

        let unknown_column = manager
            .insert_row(DbInsertRowInput {
                session_id: state.session_id.clone(),
                database: None,
                table: "items".to_owned(),
                values: vec![DbUpdateValueInput {
                    column: "missing".to_owned(),
                    value: Some("x".to_owned()),
                }],
            })
            .await;
        assert_eq!(unknown_column.expect_err("unknown").code, "dbUnknownColumn");

        let deleted = manager
            .delete_row(DbDeleteRowInput {
                session_id: state.session_id.clone(),
                database: Some("main".to_owned()),
                table: "items".to_owned(),
                primary_keys: vec![DbUpdateValueInput {
                    column: "id".to_owned(),
                    value: Some("1".to_owned()),
                }],
            })
            .await
            .expect("delete");
        assert_eq!(deleted.rows_affected, 1);

        let data = manager
            .table_data(DbTableDataInput {
                session_id: state.session_id.clone(),
                database: Some("main".to_owned()),
                table: "items".to_owned(),
                limit: 100,
                offset: 0,
            })
            .await
            .expect("table data");
        assert_eq!(data.rows.len(), 1);
        assert_eq!(data.rows[0][1].text.as_deref(), Some("beta"));
        assert_eq!(data.rows[0][2].text.as_deref(), Some("n/a"));

        let unsupported = manager
            .create_database(DbCreateDatabaseInput {
                session_id: state.session_id.clone(),
                name: "other".to_owned(),
                charset: None,
                collation: None,
            })
            .await;
        assert_eq!(unsupported.expect_err("sqlite").code, "dbUnsupported");
        assert!(manager.disconnect(&state.session_id).await);
    }
}
