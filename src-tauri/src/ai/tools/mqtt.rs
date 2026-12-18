//! MQTT tools operating on live connections that were started in the app.
//! Passwords are never persisted by the MQTT client and never reach the model.

use serde_json::{Value, json};

use crate::tools::model::{MqttPublishInput, MqttSubscribeInput};

use super::super::model::{ToolFeature, ToolRisk};
use super::super::runtime::{AiRuntime, ToolCallCtx, error_message};
use super::{ToolDef, parse_args, string_arg};

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "mqtt_brokers",
            description: "List configured MQTT brokers and their connection status.",
            feature: ToolFeature::Mqtt,
            risk: ToolRisk::Read,
            schema: || json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "mqtt_publish",
            description: "Publish an MQTT message through an already connected broker.",
            feature: ToolFeature::Mqtt,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "brokerId": { "type": "string" },
                        "topic": { "type": "string" },
                        "payload": { "type": "string" },
                        "payloadMode": { "type": "string", "enum": ["text", "hex"], "default": "text" },
                        "qos": { "type": "integer", "enum": [0, 1, 2], "default": 0 },
                        "retain": { "type": "boolean", "default": false }
                    },
                    "required": ["brokerId", "topic", "payload"]
                })
            },
        },
        ToolDef {
            name: "mqtt_subscribe",
            description: "Add a subscription on a connected MQTT broker.",
            feature: ToolFeature::Mqtt,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "brokerId": { "type": "string" },
                        "topic": { "type": "string" },
                        "qos": { "type": "integer", "enum": [0, 1, 2], "default": 0 }
                    },
                    "required": ["brokerId", "topic"]
                })
            },
        },
        ToolDef {
            name: "mqtt_unsubscribe",
            description: "Remove a subscription from a connected MQTT broker.",
            feature: ToolFeature::Mqtt,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "brokerId": { "type": "string" },
                        "topic": { "type": "string" }
                    },
                    "required": ["brokerId", "topic"]
                })
            },
        },
        ToolDef {
            name: "mqtt_stop",
            description: "Disconnect an MQTT broker connection.",
            feature: ToolFeature::Mqtt,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "brokerId": { "type": "string" } },
                    "required": ["brokerId"]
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
        "mqtt_brokers" => Ok(json!({
            "brokers": ctx.inventory.mqtt_brokers.iter().map(|broker| json!({
                "id": broker.id,
                "name": broker.name,
                "host": broker.host,
                "port": broker.port,
                "status": broker.status,
            })).collect::<Vec<_>>()
        })),
        "mqtt_publish" => match parse_args::<MqttPublishInput>(args) {
            Ok(input) => match runtime.mqtt.publish(input).await {
                Ok(()) => Ok(json!({ "published": true })),
                Err(error) => Err(error_message(error)),
            },
            Err(error) => Err(error),
        },
        "mqtt_subscribe" => match parse_args::<MqttSubscribeInput>(args) {
            Ok(input) => match runtime.mqtt.subscribe(input).await {
                Ok(()) => Ok(json!({ "subscribed": true })),
                Err(error) => Err(error_message(error)),
            },
            Err(error) => Err(error),
        },
        "mqtt_unsubscribe" => {
            let broker_id = match string_arg(&args, "brokerId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let topic = match string_arg(&args, "topic") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            match runtime.mqtt.unsubscribe(&broker_id, &topic).await {
                Ok(()) => Ok(json!({ "unsubscribed": true })),
                Err(error) => Err(error_message(error)),
            }
        }
        "mqtt_stop" => {
            let broker_id = match string_arg(&args, "brokerId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let stopped = runtime.mqtt.stop(&broker_id).await;
            Ok(json!({ "brokerId": broker_id, "stopped": stopped }))
        }
        _ => return None,
    };
    Some(result)
}
