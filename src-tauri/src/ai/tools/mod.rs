//! Unified tool registry shared by the built-in AI assistant and the MCP
//! stdio server. Each feature module supplies definitions and dispatch.

pub mod automation;
pub mod database;
pub mod files;
pub mod fileserver;
pub mod knowledge;
pub mod mqtt;
pub mod network;
pub mod scans;
pub mod ssh;
pub mod web;
pub mod workspace;
mod workspace_schema;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::model::{AiConfig, ToolFeature, ToolRisk};
use super::redact::{scrub, truncate_text};
use super::runtime::{AiRuntime, ToolCallCtx};

#[derive(Clone)]
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub feature: ToolFeature,
    pub risk: ToolRisk,
    pub schema: fn() -> Value,
}

impl ToolDef {
    pub fn input_schema(&self) -> Value {
        (self.schema)()
    }

    /// OpenAI-compatible function tool descriptor.
    pub fn openai(&self) -> Value {
        json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": self.input_schema()
            }
        })
    }

    /// MCP `tools/list` descriptor (with safety annotations).
    pub fn mcp(&self) -> Value {
        json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": self.input_schema(),
            "annotations": {
                "readOnlyHint": self.risk == ToolRisk::Read,
                "destructiveHint": matches!(self.risk, ToolRisk::Write | ToolRisk::Sensitive)
            }
        })
    }
}

pub fn definitions() -> Vec<ToolDef> {
    let mut all = Vec::new();
    all.extend(workspace_schema::definitions());
    all.extend(scans::definitions());
    all.extend(network::definitions());
    all.extend(web::definitions());
    all.extend(files::definitions());
    all.extend(ssh::definitions());
    all.extend(database::definitions());
    all.extend(mqtt::definitions());
    all.extend(automation::definitions());
    all.extend(fileserver::definitions());
    all.extend(knowledge::definitions());
    all
}

pub fn find_def(name: &str) -> Option<ToolDef> {
    definitions()
        .into_iter()
        .find(|definition| definition.name == name)
}

/// Tool definitions allowed by the current capability switches.
pub fn available_definitions(config: &AiConfig) -> Vec<ToolDef> {
    definitions()
        .into_iter()
        .filter(|definition| definition.feature.allows(&config.capabilities))
        .collect()
}

pub fn openai_tools(config: &AiConfig) -> Vec<Value> {
    available_definitions(config)
        .iter()
        .map(ToolDef::openai)
        .collect()
}

pub fn mcp_tools(config: &AiConfig) -> Vec<Value> {
    available_definitions(config)
        .iter()
        .map(ToolDef::mcp)
        .collect()
}

/// SQL read-only classification (also used for approval gating).
pub fn is_read_only_sql(sql: &str) -> bool {
    let mut text = sql.trim();
    // Strip leading comments.
    loop {
        if let Some(rest) = text.strip_prefix("--")
            && let Some(index) = rest.find('\n')
        {
            text = rest[index + 1..].trim_start();
            continue;
        }
        if let Some(rest) = text.strip_prefix("/*")
            && let Some(index) = rest.find("*/")
        {
            text = rest[index + 2..].trim_start();
            continue;
        }
        break;
    }
    let trimmed_end = text.trim_end().trim_end_matches(';').trim_end();
    if trimmed_end.contains(';') {
        // Multiple statements are never treated as read-only.
        return false;
    }
    let keyword: String = trimmed_end
        .chars()
        .take_while(|character| character.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_uppercase();
    matches!(
        keyword.as_str(),
        "SELECT" | "SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN" | "PRAGMA" | "VALUES"
    )
}

/// Dynamic risk for tools whose impact depends on their arguments.
pub fn risk_for(def: &ToolDef, args: &Value) -> ToolRisk {
    match def.name {
        "network_http_request" => {
            let method = args
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_ascii_uppercase();
            if matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS") {
                ToolRisk::Read
            } else {
                ToolRisk::Write
            }
        }
        "db_query" => {
            let sql = args.get("sql").and_then(Value::as_str).unwrap_or_default();
            if is_read_only_sql(sql) {
                ToolRisk::Read
            } else {
                ToolRisk::Sensitive
            }
        }
        "network_snmp_query" => {
            let operation = args
                .get("operation")
                .and_then(Value::as_str)
                .unwrap_or("get")
                .trim()
                .to_ascii_lowercase();
            if operation == "set" {
                ToolRisk::Sensitive
            } else {
                ToolRisk::Read
            }
        }
        "automation_task_validate" => ToolRisk::Read,
        _ => def.risk,
    }
}

pub fn summarize_call(def: &ToolDef, args: &Value) -> String {
    let compact = serde_json::to_string(args).unwrap_or_else(|_| "{}".to_owned());
    let compact = truncate_text(&scrub(&compact), 220);
    format!("{} {}", def.name, compact)
}

pub fn parse_args<T: DeserializeOwned>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|error| format!("参数无效: {error}"))
}

pub fn to_value<T: Serialize>(value: &T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| format!("序列化结果失败: {error}"))
}

pub fn string_arg(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("缺少参数 {key}"))
}

pub fn optional_string(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Dispatch a tool call to its feature module.
pub async fn dispatch(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    name: &str,
    args: Value,
) -> Result<Value, String> {
    let Some(def) = find_def(name) else {
        return Err(format!("未知工具: {name}"));
    };
    let result = match def.feature {
        ToolFeature::Workspace => workspace::dispatch(runtime, ctx, name, args).await,
        ToolFeature::Scans => scans::dispatch(runtime, ctx, name, args).await,
        ToolFeature::NetworkTools if web::owns(name) => {
            Some(web::dispatch(runtime, ctx, name, args).await)
        }
        ToolFeature::NetworkTools => network::dispatch(runtime, ctx, name, args).await,
        ToolFeature::LocalFiles => files::dispatch(runtime, ctx, name, args).await,
        ToolFeature::Ssh => ssh::dispatch(runtime, ctx, name, args).await,
        ToolFeature::Database => database::dispatch(runtime, ctx, name, args).await,
        ToolFeature::Mqtt => mqtt::dispatch(runtime, ctx, name, args).await,
        ToolFeature::Automation => automation::dispatch(runtime, ctx, name, args).await,
        ToolFeature::Fileserver => fileserver::dispatch(runtime, ctx, name, args).await,
        ToolFeature::Knowledge => knowledge::dispatch(runtime, ctx, name, args).await,
    };
    result.unwrap_or_else(|| Err(format!("工具未实现: {name}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_unique_tool_names_and_no_secret_tools() {
        let defs = definitions();
        let mut names: Vec<&str> = defs.iter().map(|definition| definition.name).collect();
        names.sort_unstable();
        let unique = {
            let mut copy = names.clone();
            copy.dedup();
            copy
        };
        assert_eq!(names, unique, "tool names must be unique");
        for forbidden in ["secret_load", "secret_save", "secret_delete"] {
            assert!(!names.contains(&forbidden));
        }
        assert!(names.contains(&"ssh_execute"));
        assert!(names.contains(&"workspace_snapshot"));
        assert!(names.contains(&"reports_save"));
        for definition in &defs {
            let schema = definition.input_schema();
            assert!(
                schema.is_object(),
                "{} schema must be an object",
                definition.name
            );
            let mcp = definition.mcp();
            assert_eq!(mcp["name"], definition.name);
            assert!(mcp["annotations"]["readOnlyHint"].is_boolean());
        }
    }

    #[test]
    fn capability_switches_filter_tools() {
        let mut config = AiConfig::default();
        config.capabilities.ssh = false;
        config.capabilities.mqtt = false;
        let names: Vec<&str> = available_definitions(&config)
            .iter()
            .map(|definition| definition.name)
            .collect();
        assert!(!names.iter().any(|name| name.starts_with("ssh_")));
        assert!(!names.iter().any(|name| name.starts_with("mqtt_")));
        assert!(names.contains(&"workspace_snapshot"));
        assert!(names.contains(&"reports_save"));
    }

    #[test]
    fn classifies_sql_read_only_statements() {
        assert!(is_read_only_sql("SELECT * FROM devices"));
        assert!(is_read_only_sql("  -- comment\n SHOW TABLES;"));
        assert!(is_read_only_sql("/* x */ PRAGMA table_info(devices)"));
        assert!(is_read_only_sql("describe devices"));
        assert!(!is_read_only_sql("UPDATE devices SET name='x'"));
        assert!(!is_read_only_sql("SELECT 1; DROP TABLE devices"));
        assert!(!is_read_only_sql(
            "WITH x AS (SELECT 1) INSERT INTO t SELECT * FROM x"
        ));
        assert!(!is_read_only_sql("DELETE FROM devices"));
    }

    #[test]
    fn dynamic_risk_for_http_and_sql() {
        let http = find_def("network_http_request").expect("http tool");
        assert_eq!(
            risk_for(&http, &json!({"method": "get", "url": "http://x"})),
            ToolRisk::Read
        );
        assert_eq!(
            risk_for(&http, &json!({"method": "POST", "url": "http://x"})),
            ToolRisk::Write
        );
        let sql = find_def("db_query").expect("db tool");
        assert_eq!(risk_for(&sql, &json!({"sql": "SELECT 1"})), ToolRisk::Read);
        assert_eq!(
            risk_for(&sql, &json!({"sql": "DELETE FROM t"})),
            ToolRisk::Sensitive
        );
    }
}
