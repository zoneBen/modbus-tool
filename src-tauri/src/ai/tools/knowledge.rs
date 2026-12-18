//! Cross-cutting context and knowledge-base tools (alerts, recent frames,
//! diagnosis reports).

use serde_json::{Value, json};

use super::super::model::{AiReportInput, ToolFeature, ToolRisk};
use super::super::runtime::{AiRuntime, ToolCallCtx};
use super::{ToolDef, parse_args, to_value};

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "current_alerts",
            description: "List recent alert events provided by the app UI (triggered and recovered).",
            feature: ToolFeature::Knowledge,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "triggeredOnly": { "type": "boolean", "default": false }
                    }
                })
            },
        },
        ToolDef {
            name: "recent_frames",
            description: "List recent Modbus frames collected in the UI monitor (summary, direction, status, latency).",
            feature: ToolFeature::Knowledge,
            risk: ToolRisk::Read,
            schema: || json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "reports_search",
            description: "Search saved diagnosis reports (knowledge base). Returns matching titles, problems, root causes and summaries.",
            feature: ToolFeature::Knowledge,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 10 }
                    }
                })
            },
        },
        ToolDef {
            name: "reports_save",
            description: "Save a structured diagnosis report into the searchable local knowledge base. Include evidence, root cause, fix and verification; reference automation history ids / alert identifiers when relevant.",
            feature: ToolFeature::Knowledge,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "problem": { "type": "string" },
                        "rootCause": { "type": "string" },
                        "summary": { "type": "string" },
                        "content": { "type": "string", "description": "Full Markdown report with evidence" },
                        "relatedAlertIds": { "type": "array", "items": { "type": "string" } },
                        "relatedHistoryIds": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["title", "problem", "rootCause", "content"]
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
        "current_alerts" => {
            let triggered_only = args
                .get("triggeredOnly")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let alerts: Vec<_> = ctx
                .inventory
                .recent_alerts
                .iter()
                .filter(|alert| !triggered_only || alert.triggered)
                .take(50)
                .collect();
            to_value(&alerts)
        }
        "recent_frames" => {
            let frames: Vec<_> = ctx.inventory.recent_frames.iter().take(50).collect();
            Ok(json!({
                "frames": frames,
                "note": "Frames come from the UI monitor since the app started; raw bytes are omitted."
            }))
        }
        "reports_search" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(10)
                .clamp(1, 50) as usize;
            let reports = runtime.store.list_reports(query);
            let total = reports.len();
            let limited: Vec<_> = reports.into_iter().take(limit).collect();
            Ok(json!({ "reports": limited, "total": total }))
        }
        "reports_save" => match parse_args::<AiReportInput>(args) {
            Ok(input) => match runtime.store.save_report(ctx.conversation_id, &input) {
                Ok(report) => to_value(&report),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        },
        _ => return None,
    };
    Some(result)
}
