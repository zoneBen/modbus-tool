//! Database inspection tools. Connections use configured DB profiles and their
//! saved passwords from the local SecretStore; SQL writes require approval.

use serde_json::{Value, json};

use crate::tools::model::{
    DbCompareInput, DbConnectInput, DbCreateDatabaseInput, DbDataCompareInput, DbDeleteRowInput,
    DbImportInput, DbInsertRowInput, DbQueryInput, DbTableDataInput, DbUpdateRowInput,
};

use super::super::model::{ToolFeature, ToolRisk};
use super::super::runtime::{
    AiRuntime, ToolCallCtx, describe_db_targets, error_message, resolve_db_target,
};
use super::{ToolDef, optional_string, parse_args, string_arg, to_value};

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "db_targets",
            description: "List configured database profiles (name, engine, host, database; passwords are never included).",
            feature: ToolFeature::Database,
            risk: ToolRisk::Read,
            schema: || json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "db_list",
            description: "List live database connections.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Read,
            schema: || json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "db_connect",
            description: "Connect a configured database profile by name/id using its saved password (see db_targets). Raw connection fields are only for external MCP clients.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "target": { "type": "string", "description": "Configured DB profile name or id" },
                        "timeoutMs": { "type": "integer", "default": 15000 },
                        "engine": { "type": "string", "enum": ["mysql", "sqlite"], "description": "External MCP only" },
                        "name": { "type": "string", "description": "External MCP only" },
                        "host": { "type": "string", "description": "External MCP only" },
                        "port": { "type": "integer", "description": "External MCP only" },
                        "username": { "type": "string", "description": "External MCP only" },
                        "password": { "type": "string", "description": "External MCP only; never use in chat" },
                        "database": { "type": "string", "description": "External MCP only" },
                        "filePath": { "type": "string", "description": "External MCP only" },
                        "create": { "type": "boolean", "description": "External MCP only" },
                        "tls": { "type": "boolean", "description": "External MCP only" }
                    }
                })
            },
        },
        ToolDef {
            name: "db_disconnect",
            description: "Disconnect a live database session.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "sessionId": { "type": "string" } },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "db_databases",
            description: "List databases available on a live database session.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "sessionId": { "type": "string" } },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "db_create_database",
            description: "Create a new database on a live MySQL session (CREATE DATABASE). SQLite sessions are file-based and unsupported. Requires confirmation.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "name": { "type": "string" },
                        "charset": { "type": "string", "description": "Optional MySQL character set, e.g. utf8mb4" },
                        "collation": { "type": "string", "description": "Optional MySQL collation, e.g. utf8mb4_general_ci" }
                    },
                    "required": ["sessionId", "name"]
                })
            },
        },
        ToolDef {
            name: "db_tables",
            description: "List tables and views in a database.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "database": { "type": "string" }
                    },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "db_table_data",
            description: "Browse rows of a table (limited).",
            feature: ToolFeature::Database,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "database": { "type": "string" },
                        "table": { "type": "string" },
                        "limit": { "type": "integer", "default": 100 },
                        "offset": { "type": "integer", "default": 0 }
                    },
                    "required": ["sessionId", "table"]
                })
            },
        },
        ToolDef {
            name: "db_table_meta",
            description: "Inspect columns and primary keys of a table.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "database": { "type": "string" },
                        "table": { "type": "string" }
                    },
                    "required": ["sessionId", "table"]
                })
            },
        },
        ToolDef {
            name: "db_query",
            description: "Run SQL on a live database session. SELECT/SHOW/DESCRIBE/EXPLAIN/PRAGMA are read-only; any other statement is treated as a sensitive write and requires confirmation.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "database": { "type": "string" },
                        "sql": { "type": "string" },
                        "maxRows": { "type": "integer", "default": 200 },
                        "timeoutMs": { "type": "integer", "default": 15000 }
                    },
                    "required": ["sessionId", "sql"]
                })
            },
        },
        ToolDef {
            name: "db_update_row",
            description: "Update a single row identified by primary keys.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "database": { "type": "string" },
                        "table": { "type": "string" },
                        "primaryKeys": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "column": { "type": "string" },
                                    "value": { "type": ["string", "null"] }
                                },
                                "required": ["column"]
                            }
                        },
                        "changes": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "column": { "type": "string" },
                                    "value": { "type": ["string", "null"] }
                                },
                                "required": ["column"]
                            }
                        }
                    },
                    "required": ["sessionId", "table", "primaryKeys", "changes"]
                })
            },
        },
        ToolDef {
            name: "db_insert_row",
            description: "Insert a row into a table (omitted columns use their defaults/NULL). Requires confirmation.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "database": { "type": "string" },
                        "table": { "type": "string" },
                        "values": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "column": { "type": "string" },
                                    "value": { "type": ["string", "null"] }
                                },
                                "required": ["column"]
                            }
                        }
                    },
                    "required": ["sessionId", "table", "values"]
                })
            },
        },
        ToolDef {
            name: "db_delete_row",
            description: "Delete a single row identified by primary keys. Requires confirmation.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "database": { "type": "string" },
                        "table": { "type": "string" },
                        "primaryKeys": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "column": { "type": "string" },
                                    "value": { "type": ["string", "null"] }
                                },
                                "required": ["column"]
                            }
                        }
                    },
                    "required": ["sessionId", "table", "primaryKeys"]
                })
            },
        },
        ToolDef {
            name: "db_compare_structure",
            description: "Compare table structures between two live database sessions.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sourceSessionId": { "type": "string" },
                        "sourceDatabase": { "type": "string" },
                        "targetSessionId": { "type": "string" },
                        "targetDatabase": { "type": "string" }
                    },
                    "required": ["sourceSessionId", "targetSessionId"]
                })
            },
        },
        ToolDef {
            name: "db_compare_data",
            description: "Compare rows of a table between two live database sessions.",
            feature: ToolFeature::Database,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sourceSessionId": { "type": "string" },
                        "sourceDatabase": { "type": "string" },
                        "sourceTable": { "type": "string" },
                        "targetSessionId": { "type": "string" },
                        "targetDatabase": { "type": "string" },
                        "targetTable": { "type": "string" },
                        "limit": { "type": "integer", "default": 5000 }
                    },
                    "required": ["sourceSessionId", "sourceTable", "targetSessionId", "targetTable"]
                })
            },
        },
        ToolDef {
            name: "db_import_sql",
            description: "Import a local SQL file into a database session (runs statements; dangerous, requires confirmation).",
            feature: ToolFeature::Database,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "database": { "type": "string" },
                        "filePath": { "type": "string" },
                        "stopOnError": { "type": "boolean", "default": true }
                    },
                    "required": ["sessionId", "filePath"]
                })
            },
        },
    ]
}

pub async fn dispatch(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    name: &str,
    args: Value,
) -> Option<Result<Value, String>> {
    let result = match name {
        "db_targets" => Ok(json!({ "targets": describe_db_targets(runtime, ctx.inventory) })),
        "db_list" => match to_value(&runtime.database.list()) {
            Ok(value) => Ok(json!({ "sessions": value })),
            Err(error) => Err(error),
        },
        "db_connect" => db_connect_tool(runtime, ctx, args).await,
        "db_disconnect" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let disconnected = runtime.database.disconnect(&session_id).await;
            Ok(json!({ "sessionId": session_id, "disconnected": disconnected }))
        }
        "db_databases" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            direct(runtime.database.databases(&session_id).await)
        }
        "db_create_database" => match parse_args::<DbCreateDatabaseInput>(args) {
            Ok(input) => match runtime.database.create_database(input).await {
                Ok(()) => Ok(json!({ "created": true })),
                Err(error) => Err(error_message(error)),
            },
            Err(error) => Err(error),
        },
        "db_tables" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let database = optional_string(&args, "database");
            direct(runtime.database.tables(&session_id, database).await)
        }
        "db_table_data" => match parse_args::<DbTableDataInput>(args) {
            Ok(input) => direct(runtime.database.table_data(input).await),
            Err(error) => Err(error),
        },
        "db_table_meta" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let database = optional_string(&args, "database");
            let table = match string_arg(&args, "table") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            direct(
                runtime
                    .database
                    .table_meta(&session_id, database, &table)
                    .await,
            )
        }
        "db_query" => match parse_args::<DbQueryInput>(args) {
            Ok(input) => direct(runtime.database.query(input).await),
            Err(error) => Err(error),
        },
        "db_update_row" => match parse_args::<DbUpdateRowInput>(args) {
            Ok(input) => direct(runtime.database.update_row(input).await),
            Err(error) => Err(error),
        },
        "db_insert_row" => match parse_args::<DbInsertRowInput>(args) {
            Ok(input) => direct(runtime.database.insert_row(input).await),
            Err(error) => Err(error),
        },
        "db_delete_row" => match parse_args::<DbDeleteRowInput>(args) {
            Ok(input) => direct(runtime.database.delete_row(input).await),
            Err(error) => Err(error),
        },
        "db_compare_structure" => match parse_args::<DbCompareInput>(args) {
            Ok(input) => direct(runtime.database.compare_structure(input).await),
            Err(error) => Err(error),
        },
        "db_compare_data" => match parse_args::<DbDataCompareInput>(args) {
            Ok(input) => direct(runtime.database.compare_data(input).await),
            Err(error) => Err(error),
        },
        "db_import_sql" => match parse_args::<DbImportInput>(args) {
            Ok(input) => direct(runtime.database.import_sql(input).await),
            Err(error) => Err(error),
        },
        _ => return None,
    };
    Some(result)
}

fn direct<T: serde::Serialize>(
    result: crate::tools::model::ToolResult<T>,
) -> Result<Value, String> {
    match result {
        Ok(value) => to_value(&value),
        Err(error) => Err(error_message(error)),
    }
}

async fn db_connect_tool(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    args: Value,
) -> Result<Value, String> {
    let timeout_ms = args
        .get("timeoutMs")
        .and_then(Value::as_u64)
        .unwrap_or(15_000)
        .clamp(1_000, 120_000);
    let input = if let Some(target) = optional_string(&args, "target") {
        let (_, mut input) = resolve_db_target(runtime, ctx.inventory, &target)?;
        input.timeout_ms = timeout_ms;
        input
    } else if ctx.allow_raw_credentials {
        let mut input: DbConnectInput = parse_args(args)?;
        input.timeout_ms = timeout_ms;
        input
    } else {
        return Err(
            "请使用 target 指定已配置的数据库连接（可先调用 db_targets 查看）。密码由本地安全存储加载，不要在对话中索要密码。"
                .to_owned(),
        );
    };
    direct(runtime.database.connect(input).await)
}
