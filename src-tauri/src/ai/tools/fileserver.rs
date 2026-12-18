//! Web file server tools.

use serde_json::{Value, json};

use crate::tools::model::FileServerStartInput;

use super::super::model::{ToolFeature, ToolRisk};
use super::super::runtime::{AiRuntime, ToolCallCtx, error_message};
use super::{ToolDef, optional_string, parse_args, to_value};

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "fileserver_status",
            description: "Get the status of the built-in web file server (optional directory listing).",
            feature: ToolFeature::Fileserver,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Optional relative directory to list" }
                    }
                })
            },
        },
        ToolDef {
            name: "fileserver_start",
            description: "Start the built-in web file server exposing a local directory over HTTP (no access password; sensitive).",
            feature: ToolFeature::Fileserver,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "root": { "type": "string", "description": "Directory to share" },
                        "host": { "type": "string", "default": "127.0.0.1" },
                        "port": { "type": "integer", "default": 80 }
                    },
                    "required": ["root"]
                })
            },
        },
        ToolDef {
            name: "fileserver_stop",
            description: "Stop the built-in web file server.",
            feature: ToolFeature::Fileserver,
            risk: ToolRisk::Write,
            schema: || json!({ "type": "object", "properties": {} }),
        },
    ]
}

pub async fn dispatch(
    runtime: &AiRuntime,
    _ctx: &ToolCallCtx<'_>,
    name: &str,
    args: Value,
) -> Option<Result<Value, String>> {
    let result = match name {
        "fileserver_status" => {
            let path = optional_string(&args, "path").unwrap_or_default();
            match runtime.fileserver.snapshot(&path).await {
                Ok(status) => to_value(&status),
                Err(error) => Err(error_message(error)),
            }
        }
        "fileserver_start" => match parse_args::<FileServerStartInput>(args) {
            Ok(input) => match runtime.fileserver.start(input).await {
                Ok(status) => to_value(&status),
                Err(error) => Err(error_message(error)),
            },
            Err(error) => Err(error),
        },
        "fileserver_stop" => match runtime.fileserver.stop().await {
            Ok(status) => to_value(&status),
            Err(error) => Err(error_message(error)),
        },
        _ => return None,
    };
    Some(result)
}
