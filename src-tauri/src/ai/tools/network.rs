//! Network diagnostic tools (ping, DNS, traceroute, ports, HTTP, SNMP, ...).

use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::event::AppEvent;
use crate::tools::event::ToolEventDto;
use crate::tools::model::{
    DiscoveryInput, DnsQueryInput, HttpRequestInput, PingInput, PortListInput, SnmpInput,
    SpeedTestInput, SslCertInput, TelnetTestInput, TracerouteInput,
};
use crate::tools::{
    discovery, dns, http_client, ports, public_ip, snmp, speedtest, ssl_cert, telnet,
};

use super::super::model::{ToolFeature, ToolRisk};
use super::super::runtime::{AiRuntime, ToolCallCtx, error_message};
use super::{ToolDef, parse_args, to_value};

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "network_ping",
            description: "ICMP ping one or more hosts/CIDRs and return per-host loss and latency statistics.",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "targets": { "type": "string", "description": "Host, IP, or CIDR list separated by comma/space" },
                        "count": { "type": "integer", "minimum": 1, "maximum": 10, "default": 3 },
                        "intervalMs": { "type": "integer", "default": 200 },
                        "timeoutMs": { "type": "integer", "default": 1000 },
                        "concurrency": { "type": "integer", "default": 16 },
                        "payloadSize": { "type": "integer", "default": 32 },
                        "waitTimeoutSecs": { "type": "integer", "minimum": 5, "maximum": 300, "default": 120 }
                    },
                    "required": ["targets"]
                })
            },
        },
        ToolDef {
            name: "network_traceroute",
            description: "Trace the network path to a target host (ICMP TTL probes).",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "target": { "type": "string" },
                        "maxHops": { "type": "integer", "default": 30 },
                        "probes": { "type": "integer", "default": 3 },
                        "timeoutMs": { "type": "integer", "default": 1000 },
                        "resolveNames": { "type": "boolean", "default": true },
                        "waitTimeoutSecs": { "type": "integer", "minimum": 5, "maximum": 300, "default": 180 }
                    },
                    "required": ["target"]
                })
            },
        },
        ToolDef {
            name: "network_dns_query",
            description: "Resolve DNS records (A/AAAA/CNAME/MX/TXT/NS/SOA/SRV/PTR/CAA).",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "recordType": { "type": "string", "default": "A" },
                        "server": { "type": "string" },
                        "timeoutMs": { "type": "integer", "default": 5000 }
                    },
                    "required": ["name"]
                })
            },
        },
        ToolDef {
            name: "network_telnet_test",
            description: "Open a TCP connection to test reachability/service and optionally send a text or hex payload and capture the banner.",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "host": { "type": "string" },
                        "port": { "type": "integer" },
                        "timeoutMs": { "type": "integer", "default": 5000 },
                        "readTimeoutMs": { "type": "integer", "default": 800 },
                        "payload": { "type": "string" },
                        "payloadMode": { "type": "string", "enum": ["ascii", "hex"], "default": "ascii" },
                        "appendCr": { "type": "boolean" },
                        "appendLf": { "type": "boolean" }
                    },
                    "required": ["host", "port"]
                })
            },
        },
        ToolDef {
            name: "network_http_request",
            description: "Send an HTTP(S) request. GET/HEAD/OPTIONS are read-only; other methods require confirmation.",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "method": { "type": "string" },
                        "url": { "type": "string" },
                        "headers": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": { "name": { "type": "string" }, "value": { "type": "string" } },
                                "required": ["name", "value"]
                            }
                        },
                        "body": { "type": "string" },
                        "bodyMode": { "type": "string", "enum": ["none", "raw", "json", "form", "multipart"], "default": "raw" },
                        "formFields": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": { "name": { "type": "string" }, "value": { "type": "string" } }
                            }
                        },
                        "uploadPath": { "type": "string" },
                        "uploadField": { "type": "string" },
                        "timeoutMs": { "type": "integer", "default": 5000 },
                        "followRedirects": { "type": "boolean", "default": true },
                        "caPath": { "type": "string" }
                    },
                    "required": ["method", "url"]
                })
            },
        },
        ToolDef {
            name: "network_ssl_cert",
            description: "Inspect the TLS certificate chain and expiry of a TLS endpoint.",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "host": { "type": "string" },
                        "port": { "type": "integer", "default": 443 },
                        "serverName": { "type": "string" },
                        "timeoutMs": { "type": "integer", "default": 5000 }
                    },
                    "required": ["host"]
                })
            },
        },
        ToolDef {
            name: "network_snmp_query",
            description: "Query (get/walk) or set SNMP OIDs. SNMP set is treated as a sensitive write operation.",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "host": { "type": "string" },
                        "port": { "type": "integer", "default": 161 },
                        "version": { "type": "string", "enum": ["1", "2c", "3"], "default": "2c" },
                        "community": { "type": "string", "default": "public" },
                        "operation": { "type": "string", "enum": ["get", "walk", "set"], "default": "get" },
                        "oids": { "type": "array", "items": { "type": "string" } },
                        "valueType": { "type": "string", "default": "string" },
                        "value": { "type": "string" },
                        "timeoutMs": { "type": "integer", "default": 5000 },
                        "retries": { "type": "integer", "default": 1 },
                        "v3": {
                            "type": "object",
                            "properties": {
                                "username": { "type": "string" },
                                "securityLevel": { "type": "string" },
                                "authProtocol": { "type": "string" },
                                "authPassword": { "type": "string" },
                                "contextName": { "type": "string" }
                            }
                        }
                    },
                    "required": ["host"]
                })
            },
        },
        ToolDef {
            name: "network_arp_scan",
            description: "Scan a local IPv4 CIDR with ARP (native Windows; optional Npcap enhanced MAC conflict detection).",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "cidr": { "type": "string" },
                        "timeoutMs": { "type": "integer", "default": 2500 },
                        "concurrency": { "type": "integer", "default": 32 },
                        "enhanced": { "type": "boolean", "default": false },
                        "adapterName": { "type": "string" },
                        "interfaceName": { "type": "string" }
                    },
                    "required": ["cidr"]
                })
            },
        },
        ToolDef {
            name: "network_lan_discovery",
            description: "Passively discover LAN devices via mDNS/SSDP.",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "timeoutMs": { "type": "integer", "default": 4000 },
                        "mdns": { "type": "boolean", "default": true },
                        "ssdp": { "type": "boolean", "default": true }
                    }
                })
            },
        },
        ToolDef {
            name: "network_public_ip",
            description: "Look up the current public IP and ISP information.",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Read,
            schema: || json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "network_speedtest",
            description: "Run a quick download/upload/latency speed test.",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "downloadBytes": { "type": "integer", "default": 25000000 },
                        "uploadBytes": { "type": "integer", "default": 10000000 },
                        "pingSamples": { "type": "integer", "default": 8 }
                    }
                })
            },
        },
        ToolDef {
            name: "network_port_list",
            description: "List local listening TCP/UDP ports with owning process.",
            feature: ToolFeature::NetworkTools,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "listeningOnly": { "type": "boolean", "default": true },
                        "filter": { "type": "string" }
                    }
                })
            },
        },
    ]
}

fn wait_timeout(args: &Value, default_secs: u64) -> u64 {
    args.get("waitTimeoutSecs")
        .and_then(Value::as_u64)
        .unwrap_or(default_secs)
        .clamp(5, 600)
}

pub async fn dispatch(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    name: &str,
    args: Value,
) -> Option<Result<Value, String>> {
    macro_rules! with_input {
        ($ty:ty, $call:expr) => {{
            match parse_args::<$ty>(args) {
                Ok(input) => direct_json($call(input).await),
                Err(error) => Err(error),
            }
        }};
    }
    let result = match name {
        "network_ping" => ping_tool(runtime, ctx, args).await,
        "network_traceroute" => traceroute_tool(runtime, ctx, args).await,
        "network_dns_query" => with_input!(DnsQueryInput, dns::query),
        "network_telnet_test" => with_input!(TelnetTestInput, telnet::test),
        "network_http_request" => with_input!(HttpRequestInput, http_client::request),
        "network_ssl_cert" => with_input!(SslCertInput, ssl_cert::inspect),
        "network_snmp_query" => with_input!(SnmpInput, snmp::query),
        "network_arp_scan" => match parse_args(args) {
            Ok(input) => direct_json(runtime.tools.arp_scan(input).await),
            Err(error) => Err(error),
        },
        "network_lan_discovery" => with_input!(DiscoveryInput, discovery::scan),
        "network_public_ip" => direct_json(public_ip::lookup().await),
        "network_speedtest" => with_input!(SpeedTestInput, speedtest::run),
        "network_port_list" => match parse_args::<PortListInput>(args) {
            Ok(input) => match ports::list(input).map_err(error_message) {
                Ok(result) => to_value(&result),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        },
        _ => return None,
    };
    Some(result)
}

fn direct_json<T: serde::Serialize>(
    result: crate::tools::model::ToolResult<T>,
) -> Result<Value, String> {
    match result {
        Ok(value) => to_value(&value),
        Err(error) => Err(error_message(error)),
    }
}

async fn ping_tool(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    args: Value,
) -> Result<Value, String> {
    let timeout_secs = wait_timeout(&args, 120);
    let input: PingInput = parse_args(args)?;
    let mut events = runtime.bus.subscribe();
    let task_id = runtime.tools.start_ping(input).map_err(error_message)?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut results = Vec::new();
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            runtime.tools.cancel(&task_id);
            return Err(format!("Ping 超时（{timeout_secs} 秒）"));
        }
        let remaining = deadline - now;
        tokio::select! {
            _ = ctx.cancel.cancelled() => {
                runtime.tools.cancel(&task_id);
                return Err("已取消".to_owned());
            }
            event = tokio::time::timeout(remaining, events.recv()) => match event {
                Err(_) => {
                    runtime.tools.cancel(&task_id);
                    return Err(format!("Ping 超时（{timeout_secs} 秒）"));
                }
                Ok(Ok(AppEvent::Tool(ToolEventDto::PingResult { task_id: id, result })))
                    if id == task_id =>
                {
                    results.push(to_value(&result)?);
                }
                Ok(Ok(AppEvent::Tool(ToolEventDto::PingDone(done)))) if done.task_id == task_id => {
                    return Ok(json!({
                        "taskId": task_id,
                        "completed": done.completed,
                        "failed": done.failed,
                        "error": done.error,
                        "results": results,
                    }));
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

async fn traceroute_tool(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    args: Value,
) -> Result<Value, String> {
    let timeout_secs = wait_timeout(&args, 180);
    let input: TracerouteInput = parse_args(args)?;
    let mut events = runtime.bus.subscribe();
    let task_id = runtime
        .tools
        .start_traceroute(input)
        .map_err(error_message)?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut hops = Vec::new();
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            runtime.tools.cancel(&task_id);
            return Err(format!("路由跟踪超时（{timeout_secs} 秒）"));
        }
        let remaining = deadline - now;
        tokio::select! {
            _ = ctx.cancel.cancelled() => {
                runtime.tools.cancel(&task_id);
                return Err("已取消".to_owned());
            }
            event = tokio::time::timeout(remaining, events.recv()) => match event {
                Err(_) => {
                    runtime.tools.cancel(&task_id);
                    return Err(format!("路由跟踪超时（{timeout_secs} 秒）"));
                }
                Ok(Ok(AppEvent::Tool(ToolEventDto::TracerouteHop { task_id: id, hop })))
                    if id == task_id =>
                {
                    hops.push(to_value(&hop)?);
                }
                Ok(Ok(AppEvent::Tool(ToolEventDto::TracerouteDone(done))))
                    if done.task_id == task_id =>
                {
                    return Ok(json!({
                        "taskId": task_id,
                        "reached": done.reached,
                        "error": done.error,
                        "hops": hops,
                    }));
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
