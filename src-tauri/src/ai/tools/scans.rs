//! Device scan tools (slave ids, register addresses, baud rates, LAN ports).

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::event::AppEvent;
use crate::model::{
    AddressScanInput, BaudScanInput, NetworkScanInput, ScanDoneDto, ScanResultDto, SlaveIdScanInput,
};

use super::super::model::{ToolFeature, ToolRisk};
use super::super::redact::truncate_text;
use super::super::runtime::{AiRuntime, ToolCallCtx};
use super::{ToolDef, parse_args};

const MAX_RETURNED_RESULTS: usize = 200;

fn link_schema() -> Value {
    json!({
        "type": "object",
        "description": "链路参数：transport=serial 需要 serialPort（可选 baudRate/dataBits/parity/stopBits），tcp/udp 需要 host 与 port",
        "properties": {
            "transport": { "type": "string", "enum": ["serial", "tcp", "udp"] },
            "framing": { "type": "string", "enum": ["rtu", "ascii", "mbap"] },
            "host": { "type": "string" },
            "port": { "type": "integer" },
            "serialPort": { "type": "string" },
            "baudRate": { "type": "integer" },
            "dataBits": { "type": "integer" },
            "parity": { "type": "string", "enum": ["none", "even", "odd"] },
            "stopBits": { "type": "integer" },
            "timeoutMs": { "type": "integer" }
        },
        "required": ["transport", "framing"]
    })
}

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "scan_slave_ids",
            description: "Scan Modbus slave IDs on a serial/TCP/UDP link and return responding units (waits until finished).",
            feature: ToolFeature::Scans,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "link": link_schema(),
                        "functionCode": { "type": "integer", "enum": [1, 2, 3, 4], "default": 3 },
                        "address": { "type": "integer", "default": 0 },
                        "quantity": { "type": "integer", "default": 1 },
                        "idStart": { "type": "integer", "minimum": 1, "maximum": 247 },
                        "idEnd": { "type": "integer", "minimum": 1, "maximum": 247 },
                        "waitTimeoutSecs": { "type": "integer", "minimum": 5, "maximum": 600, "default": 180 }
                    },
                    "required": ["link", "idStart", "idEnd"]
                })
            },
        },
        ToolDef {
            name: "scan_addresses",
            description: "Scan register addresses of a Modbus slave in blocks and report readable/non-zero ranges (waits until finished).",
            feature: ToolFeature::Scans,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "link": link_schema(),
                        "functionCode": { "type": "integer", "enum": [1, 2, 3, 4], "default": 3 },
                        "slaveId": { "type": "integer", "default": 1 },
                        "startAddress": { "type": "integer" },
                        "endAddress": { "type": "integer" },
                        "blockSize": { "type": "integer", "default": 10 },
                        "nonZeroOnly": { "type": "boolean", "default": false },
                        "waitTimeoutSecs": { "type": "integer", "minimum": 5, "maximum": 600, "default": 180 }
                    },
                    "required": ["link", "startAddress", "endAddress"]
                })
            },
        },
        ToolDef {
            name: "scan_baud_rates",
            description: "Probe a serial port across candidate baud rates to find the device's Modbus settings.",
            feature: ToolFeature::Scans,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "serialPort": { "type": "string" },
                        "framing": { "type": "string", "enum": ["rtu", "ascii"] },
                        "dataBits": { "type": "integer" },
                        "parity": { "type": "string", "enum": ["none", "even", "odd"] },
                        "stopBits": { "type": "integer" },
                        "baudRates": { "type": "array", "items": { "type": "integer" } },
                        "slaveId": { "type": "integer", "default": 1 },
                        "functionCode": { "type": "integer", "enum": [1, 2, 3, 4], "default": 3 },
                        "address": { "type": "integer", "default": 0 },
                        "quantity": { "type": "integer", "default": 1 },
                        "timeoutMs": { "type": "integer", "default": 200 },
                        "waitTimeoutSecs": { "type": "integer", "minimum": 5, "maximum": 600, "default": 180 }
                    },
                    "required": ["serialPort", "framing", "baudRates"]
                })
            },
        },
        ToolDef {
            name: "scan_network",
            description: "Scan an IPv4 CIDR across ports; reports open ports, optional service banners and optional Modbus probes.",
            feature: ToolFeature::Scans,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "cidr": { "type": "string", "description": "e.g. 192.168.1.0/24" },
                        "ports": { "type": "array", "items": { "type": "integer" } },
                        "port": { "type": "integer", "description": "Legacy single port (default 502)" },
                        "timeoutMs": { "type": "integer", "default": 400 },
                        "concurrency": { "type": "integer", "default": 64 },
                        "probeModbus": { "type": "boolean", "default": true },
                        "grabBanner": { "type": "boolean", "default": false },
                        "slaveId": { "type": "integer", "default": 1 },
                        "waitTimeoutSecs": { "type": "integer", "minimum": 5, "maximum": 600, "default": 180 }
                    },
                    "required": ["cidr"]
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
        "scan_slave_ids" => {
            match run_scan_tool::<SlaveIdScanInput>(runtime, args, |input| {
                runtime.scans.start_slave_scan(input)
            })
            .await
            {
                Ok((events, scan_id, timeout)) => {
                    wait_scan(runtime, ctx, events, scan_id, timeout).await
                }
                Err(error) => Err(error),
            }
        }
        "scan_addresses" => {
            match run_scan_tool::<AddressScanInput>(runtime, args, |input| {
                runtime.scans.start_address_scan(input)
            })
            .await
            {
                Ok((events, scan_id, timeout)) => {
                    wait_scan(runtime, ctx, events, scan_id, timeout).await
                }
                Err(error) => Err(error),
            }
        }
        "scan_baud_rates" => {
            match run_scan_tool::<BaudScanInput>(runtime, args, |input| {
                runtime.scans.start_baud_scan(input)
            })
            .await
            {
                Ok((events, scan_id, timeout)) => {
                    wait_scan(runtime, ctx, events, scan_id, timeout).await
                }
                Err(error) => Err(error),
            }
        }
        "scan_network" => {
            match run_scan_tool::<NetworkScanInput>(runtime, args, |input| {
                runtime.scans.start_network_scan(input)
            })
            .await
            {
                Ok((events, scan_id, timeout)) => {
                    wait_scan(runtime, ctx, events, scan_id, timeout).await
                }
                Err(error) => Err(error),
            }
        }
        _ => return None,
    };
    Some(result)
}

fn wait_timeout(args: &Value) -> u64 {
    args.get("waitTimeoutSecs")
        .and_then(Value::as_u64)
        .unwrap_or(180)
        .clamp(5, 600)
}

async fn run_scan_tool<T>(
    runtime: &AiRuntime,
    args: Value,
    start: impl FnOnce(T) -> String,
) -> Result<(broadcast::Receiver<AppEvent>, String, u64), String>
where
    T: serde::de::DeserializeOwned,
{
    let timeout = wait_timeout(&args);
    let input: T = parse_args(args)?;
    let events = runtime.bus.subscribe();
    let scan_id = start(input);
    Ok((events, scan_id, timeout))
}

async fn wait_scan(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    mut events: broadcast::Receiver<AppEvent>,
    scan_id: String,
    timeout_secs: u64,
) -> Result<Value, String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut results: Vec<ScanResultDto> = Vec::new();
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            runtime.scans.cancel(&scan_id);
            return Err(format!("扫描超时（{timeout_secs} 秒）"));
        }
        let remaining = deadline - now;
        tokio::select! {
            _ = ctx.cancel.cancelled() => {
                runtime.scans.cancel(&scan_id);
                return Err("已取消".to_owned());
            }
            event = tokio::time::timeout(remaining, events.recv()) => match event {
                Err(_) => {
                    runtime.scans.cancel(&scan_id);
                    return Err(format!("扫描超时（{timeout_secs} 秒）"));
                }
                Ok(Ok(AppEvent::ScanResult(result))) if result.scan_id == scan_id => {
                    results.push(result);
                }
                Ok(Ok(AppEvent::ScanDone(done))) if done.scan_id == scan_id => {
                    return Ok(summarize_scan(&done, &results));
                }
                Ok(Ok(_)) => {}
                Ok(Err(broadcast::error::RecvError::Lagged(_))) => {}
                Ok(Err(broadcast::error::RecvError::Closed)) => {
                    return Err("事件总线已关闭".to_owned());
                }
            }
        }
    }
}

fn summarize_scan(done: &ScanDoneDto, results: &[ScanResultDto]) -> Value {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for result in results {
        *counts.entry(result.status.clone()).or_insert(0) += 1;
    }
    let interesting: Vec<&ScanResultDto> = results
        .iter()
        .filter(|result| result.status != "timeout")
        .collect();
    let truncated = interesting.len() > MAX_RETURNED_RESULTS;
    let entries: Vec<Value> = interesting
        .iter()
        .take(MAX_RETURNED_RESULTS)
        .map(|result| {
            json!({
                "label": result.label,
                "status": result.status,
                "detail": result.detail,
                "latencyMs": result.latency_ms,
                "slaveId": result.slave_id,
                "address": result.address,
                "baudRate": result.baud_rate,
                "endpoint": result.endpoint,
                "port": result.port,
                "service": result.service,
                "banner": result.banner.as_deref().map(|banner| truncate_text(banner, 200)),
            })
        })
        .collect();
    let kind = serde_json::to_value(done.kind).unwrap_or(Value::Null);
    json!({
        "scanId": done.scan_id,
        "kind": kind,
        "found": done.found,
        "error": done.error,
        "totalResults": results.len(),
        "statusCounts": counts,
        "results": entries,
        "resultsTruncated": truncated,
    })
}
