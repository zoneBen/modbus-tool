//! Modbus workspace tools (sessions, definitions, registers, simulator).

use std::time::Duration;

use serde_json::{Value, json};

use crate::event::AppEvent;
use crate::model::{
    CustomWriteInput, DefinitionInput, NewSessionInput, RawSendInput, SlaveValueInput,
    UpdateSessionInput,
};

use super::super::runtime::{AiRuntime, ToolCallCtx};
use super::{parse_args, string_arg, to_value};

pub async fn dispatch(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    name: &str,
    args: Value,
) -> Option<Result<Value, String>> {
    let result = match name {
        "workspace_snapshot" => workspace_snapshot(runtime, args).await,
        "session_create" => session_create(runtime, args).await,
        "session_update" => session_update(runtime, args).await,
        "session_connect" => match require_session_id(&args) {
            Ok(session_id) => match runtime.sessions.connect(&session_id).await {
                Ok(()) => Ok(json!({ "sessionId": session_id, "connected": true })),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        },
        "session_disconnect" => match require_session_id(&args) {
            Ok(session_id) => match runtime.sessions.disconnect(&session_id).await {
                Ok(()) => Ok(json!({ "sessionId": session_id, "disconnected": true })),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        },
        "session_delete" => match require_session_id(&args) {
            Ok(session_id) => match runtime.sessions.delete_session(&session_id).await {
                Ok(()) => Ok(json!({ "sessionId": session_id, "deleted": true })),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        },
        "session_set_polling" => session_set_polling(runtime, args).await,
        "session_read_once" => session_read_once(runtime, ctx, args).await,
        "register_write" => register_write(runtime, args).await,
        "register_write_custom" => register_write_custom(runtime, args).await,
        "definition_create" => definition_create(runtime, args).await,
        "definition_update" => definition_update(runtime, args).await,
        "definition_delete" => definition_delete(runtime, args).await,
        "definition_set_enabled" => definition_set_enabled(runtime, args).await,
        "debug_start" => match require_session_id(&args) {
            Ok(session_id) => match runtime.sessions.debug_start(&session_id).await {
                Ok(()) => Ok(json!({ "sessionId": session_id, "debug": true })),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        },
        "debug_stop" => match require_session_id(&args) {
            Ok(session_id) => match runtime.sessions.debug_stop(&session_id).await {
                Ok(()) => Ok(json!({ "sessionId": session_id, "debug": false })),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        },
        "debug_send" => debug_send(runtime, args).await,
        "slave_write_value" => slave_write_value(runtime, args).await,
        _ => return None,
    };
    Some(result)
}

fn require_session_id(args: &Value) -> Result<String, String> {
    string_arg(args, "sessionId")
}

fn compact_session(session: &crate::model::SessionDto) -> Value {
    let definitions: Vec<Value> = session
        .definitions
        .iter()
        .map(|definition| {
            let points: Vec<Value> = definition
                .points
                .iter()
                .map(|point| {
                    json!({
                        "address": point.address,
                        "meaning": point.meaning,
                        "unit": point.unit,
                        "dataType": point.data_type,
                        "byteOrder": point.byte_order,
                        "scale": point.scale,
                        "offset": point.offset,
                        "alertCount": point.alerts.len(),
                    })
                })
                .collect();
            json!({
                "id": definition.id,
                "name": definition.name,
                "functionCode": definition.function_code,
                "slaveId": definition.slave_id,
                "startAddress": definition.start_address,
                "quantity": definition.quantity,
                "dataType": definition.data_type,
                "byteOrder": definition.byte_order,
                "intervalMs": definition.interval_ms,
                "enabled": definition.enabled,
                "pointCount": definition.points.len(),
                "points": points,
            })
        })
        .collect();
    json!({
        "id": session.id,
        "name": session.name,
        "role": session.role,
        "transport": session.transport,
        "framing": session.framing,
        "endpoint": session.endpoint,
        "status": session.status,
        "polling": session.polling,
        "stats": session.stats,
        "host": session.host,
        "port": session.port,
        "serialPort": session.serial_port,
        "baudRate": session.baud_rate,
        "dataBits": session.data_bits,
        "parity": session.parity,
        "stopBits": session.stop_bits,
        "timeoutMs": session.timeout_ms,
        "retries": session.retries,
        "definitions": definitions,
    })
}

async fn workspace_snapshot(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let workspace = runtime.sessions.workspace().await;
    if let Some(session_id) = args
        .get("sessionId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let session = workspace
            .sessions
            .iter()
            .find(|session| session.id == session_id)
            .ok_or_else(|| format!("会话不存在: {session_id}"))?;
        return to_value(session);
    }
    let sessions: Vec<Value> = workspace.sessions.iter().map(compact_session).collect();
    Ok(json!({
        "sessions": sessions,
        "demo": workspace.demo,
    }))
}

async fn session_create(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let mut object = args
        .as_object()
        .cloned()
        .ok_or_else(|| "参数必须是 JSON 对象".to_owned())?;
    object
        .entry("endpoint".to_owned())
        .or_insert_with(|| json!(""));
    object
        .entry("autoConnect".to_owned())
        .or_insert_with(|| json!(false));
    let input: NewSessionInput = parse_args(Value::Object(object))?;
    let session = runtime.sessions.create_session(input).await?;
    Ok(json!({
        "id": session.id,
        "name": session.name,
        "role": session.role,
        "status": session.status,
        "transport": session.transport,
        "framing": session.framing,
        "endpoint": session.endpoint,
    }))
}

async fn session_update(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let workspace = runtime.sessions.workspace().await;
    let session = workspace
        .sessions
        .iter()
        .find(|session| session.id == session_id)
        .ok_or_else(|| format!("会话不存在: {session_id}"))?;
    let mut merged =
        serde_json::to_value(session).map_err(|error| format!("序列化当前会话失败: {error}"))?;
    if let (Some(base), Some(overrides)) = (merged.as_object_mut(), args.as_object()) {
        for (key, value) in overrides {
            if key == "sessionId" {
                continue;
            }
            base.insert(key.clone(), value.clone());
        }
    }
    let input: UpdateSessionInput = parse_args(merged)?;
    runtime.sessions.update_session(&session_id, input).await?;
    Ok(json!({ "sessionId": session_id, "updated": true }))
}

async fn session_set_polling(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let enabled = args
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| "缺少参数 enabled（boolean）".to_owned())?;
    runtime.sessions.set_polling(&session_id, enabled).await?;
    Ok(json!({ "sessionId": session_id, "polling": enabled }))
}

async fn session_read_once(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    args: Value,
) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let definition_id = string_arg(&args, "definitionId")?;
    let timeout_ms = args
        .get("timeoutMs")
        .and_then(Value::as_u64)
        .unwrap_or(6_000)
        .clamp(500, 30_000);
    let mut events = runtime.bus.subscribe();
    runtime
        .sessions
        .read_once(&session_id, &definition_id)
        .await?;
    let started = tokio::time::Instant::now();
    let deadline = started + Duration::from_millis(timeout_ms);
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Ok(json!({
                "sessionId": session_id,
                "definitionId": definition_id,
                "received": false,
                "note": "读取命令已完成，但未在等待时间内收到数据快照；请检查链路状态、从站 ID 或超时设置。"
            }));
        }
        let remaining = deadline - now;
        tokio::select! {
            _ = ctx.cancel.cancelled() => return Err("已取消".to_owned()),
            event = tokio::time::timeout(remaining, events.recv()) => match event {
                Err(_) => {
                    return Ok(json!({
                        "sessionId": session_id,
                        "definitionId": definition_id,
                        "received": false,
                        "note": "未在等待时间内收到数据快照。"
                    }));
                }
                Ok(Ok(AppEvent::SessionData(snapshot)))
                    if snapshot.session_id == session_id && snapshot.definition_id == definition_id =>
                {
                    return Ok(json!({
                        "sessionId": session_id,
                        "definitionId": definition_id,
                        "received": true,
                        "snapshot": snapshot,
                    }));
                }
                Ok(Ok(_)) => {}
                Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
                Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => {
                    return Err("事件总线已关闭".to_owned());
                }
            }
        }
    }
}

async fn register_write(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let definition_id = string_arg(&args, "definitionId")?;
    let address = args
        .get("address")
        .and_then(Value::as_u64)
        .ok_or_else(|| "缺少参数 address".to_owned())?;
    let address = u16::try_from(address).map_err(|_| "address 超出 16 位范围".to_owned())?;
    let value = args
        .get("value")
        .map(|value| match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .ok_or_else(|| "缺少参数 value".to_owned())?;
    runtime
        .sessions
        .write_register(&session_id, &definition_id, address, &value)
        .await?;
    Ok(json!({
        "sessionId": session_id,
        "definitionId": definition_id,
        "address": address,
        "value": value,
        "written": true
    }))
}

async fn register_write_custom(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let definition_id = args
        .get("definitionId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let input_value = args
        .get("input")
        .cloned()
        .ok_or_else(|| "缺少参数 input".to_owned())?;
    let input: CustomWriteInput = parse_args(input_value)?;
    runtime
        .sessions
        .write_custom(&session_id, definition_id.as_deref(), input)
        .await?;
    Ok(json!({
        "sessionId": session_id,
        "definitionId": definition_id,
        "written": true
    }))
}

async fn definition_create(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let input: DefinitionInput = parse_args(
        args.get("input")
            .cloned()
            .ok_or_else(|| "缺少参数 input".to_owned())?,
    )?;
    let definition = runtime
        .sessions
        .create_definition(&session_id, input)
        .await?;
    Ok(json!({
        "id": definition.id,
        "name": definition.name,
        "sessionId": session_id,
        "functionCode": definition.function_code,
        "slaveId": definition.slave_id,
        "startAddress": definition.start_address,
        "quantity": definition.quantity,
        "created": true
    }))
}

async fn definition_update(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let definition_id = string_arg(&args, "definitionId")?;
    let input: DefinitionInput = parse_args(
        args.get("input")
            .cloned()
            .ok_or_else(|| "缺少参数 input".to_owned())?,
    )?;
    let definition = runtime
        .sessions
        .update_definition(&session_id, &definition_id, input)
        .await?;
    Ok(json!({
        "id": definition.id,
        "name": definition.name,
        "sessionId": session_id,
        "updated": true
    }))
}

async fn definition_delete(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let definition_id = string_arg(&args, "definitionId")?;
    runtime
        .sessions
        .delete_definition(&session_id, &definition_id)
        .await?;
    Ok(json!({
        "sessionId": session_id,
        "definitionId": definition_id,
        "deleted": true
    }))
}

async fn definition_set_enabled(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let definition_id = string_arg(&args, "definitionId")?;
    let enabled = args
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| "缺少参数 enabled（boolean）".to_owned())?;
    runtime
        .sessions
        .set_definition_enabled(&session_id, &definition_id, enabled)
        .await?;
    Ok(json!({
        "sessionId": session_id,
        "definitionId": definition_id,
        "enabled": enabled
    }))
}

async fn debug_send(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let input: RawSendInput = parse_args(
        args.get("input")
            .cloned()
            .ok_or_else(|| "缺少参数 input".to_owned())?,
    )?;
    let bytes = runtime.sessions.debug_send(&session_id, input).await?;
    Ok(json!({ "sessionId": session_id, "sentBytes": bytes }))
}

async fn slave_write_value(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let session_id = require_session_id(&args)?;
    let input: SlaveValueInput = parse_args(
        args.get("input")
            .cloned()
            .ok_or_else(|| "缺少参数 input".to_owned())?,
    )?;
    let address = runtime
        .sessions
        .slave_write_value(&session_id, input)
        .await?;
    Ok(json!({ "sessionId": session_id, "address": address, "written": true }))
}
