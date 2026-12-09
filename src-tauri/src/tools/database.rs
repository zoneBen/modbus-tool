use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mysql_async::consts::ColumnType;
use mysql_async::prelude::*;
use mysql_async::{Column, Conn, Opts, OptsBuilder, Row, SslOpts, Value as MyValue};
use rusqlite::Connection;
use rusqlite::types::ValueRef;
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

use super::model::{
    DbCellDto, DbColumnMetaDto, DbConnectInput, DbConnectionStateDto, DbDatabaseDto, DbQueryInput,
    DbQueryResultDto, DbTableDataInput, DbTableDto, ToolErrorDto, ToolResult,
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
        let limit = input.limit.clamp(1, 1_000);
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
                let mut conn = mysql.conn.lock().await;
                if let Some(database) = input
                    .database
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    use_database(&mut conn, database).await?;
                }
                mysql_query(&mut conn, &sql, limit, started).await
            }
            DbDriver::Sqlite(sqlite) => {
                let conn = sqlite.conn.clone();
                let table = input.table.replace('"', "\"\"");
                let sql = format!("SELECT * FROM \"{table}\" LIMIT {limit} OFFSET {offset}");
                tokio::task::spawn_blocking(move || {
                    let conn = conn.lock().unwrap_or_else(|poison| poison.into_inner());
                    sqlite_query(&conn, &sql, limit, started)
                })
                .await
                .map_err(|error| ToolErrorDto::new("dbQuery", error.to_string()))?
            }
        }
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

#[cfg(test)]
mod tests {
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
}
