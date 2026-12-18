//! Tool definitions for the Modbus workspace feature (kept separate from the
//! dispatch handlers to keep modules focused).

use serde_json::{Value, json};

use super::super::model::{ToolFeature, ToolRisk};
use super::ToolDef;

fn definition_input_schema() -> Value {
    json!({
        "type": "object",
        "description": "读取定义；points 留空时按起始地址和数量生成默认点位",
        "properties": {
            "name": { "type": "string" },
            "functionCode": { "type": "integer", "enum": [1, 2, 3, 4] },
            "slaveId": { "type": "integer", "minimum": 1, "maximum": 247 },
            "startAddress": { "type": "integer", "minimum": 0, "maximum": 65535 },
            "quantity": { "type": "integer", "minimum": 1, "maximum": 2000 },
            "dataType": {
                "type": "string",
                "enum": ["bool","i8","u8","i16","u16","i32","u32","i64","u64","f32","f64","hex","bin","ascii"]
            },
            "byteOrder": { "type": "string", "enum": ["abcd","dcba","badc","cdab"] },
            "bytePos": { "type": "string", "enum": ["low","high"] },
            "intervalMs": { "type": "integer", "minimum": 10, "maximum": 600000 },
            "enabled": { "type": "boolean" },
            "aliases": { "type": "object", "additionalProperties": { "type": "string" } },
            "points": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "address": { "type": "integer" },
                        "dataType": { "type": "string" },
                        "byteOrder": { "type": "string" },
                        "meaning": { "type": "string" },
                        "unit": { "type": "string" },
                        "scale": { "type": "number" },
                        "offset": { "type": "number" },
                        "alerts": { "type": "array", "items": { "type": "object" } }
                    },
                    "required": ["address"]
                }
            }
        },
        "required": ["name", "functionCode", "slaveId", "startAddress", "quantity", "dataType", "byteOrder", "intervalMs"]
    })
}

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "workspace_snapshot",
            description: "List Modbus workspace sessions, their connection status, stats and read definitions. Pass sessionId for the full definition detail.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string", "description": "Optional session id for full detail" }
                    }
                })
            },
        },
        ToolDef {
            name: "session_create",
            description: "Create a Modbus master/slave session (serial/tcp/udp; rtu/ascii/mbap). Defaults to disconnected; call session_connect to open the link.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "role": { "type": "string", "enum": ["master", "slave"] },
                        "transport": { "type": "string", "enum": ["serial", "tcp", "udp"] },
                        "framing": { "type": "string", "enum": ["rtu", "ascii", "mbap"] },
                        "endpoint": { "type": "string" },
                        "host": { "type": "string" },
                        "port": { "type": "integer" },
                        "serialPort": { "type": "string" },
                        "baudRate": { "type": "integer" },
                        "dataBits": { "type": "integer" },
                        "parity": { "type": "string", "enum": ["none", "even", "odd"] },
                        "stopBits": { "type": "integer" },
                        "timeoutMs": { "type": "integer" },
                        "retries": { "type": "integer" },
                        "interFrameDelayMs": { "type": "integer" },
                        "autoReconnect": { "type": "boolean" },
                        "slaveId": { "type": "integer" },
                        "autoConnect": { "type": "boolean", "default": false }
                    },
                    "required": ["name", "role", "transport", "framing"]
                })
            },
        },
        ToolDef {
            name: "session_update",
            description: "Update an existing Modbus session link/framing parameters. Only pass the fields to change.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "name": { "type": "string" },
                        "transport": { "type": "string", "enum": ["serial", "tcp", "udp"] },
                        "framing": { "type": "string", "enum": ["rtu", "ascii", "mbap"] },
                        "endpoint": { "type": "string" },
                        "host": { "type": "string" },
                        "port": { "type": "integer" },
                        "serialPort": { "type": "string" },
                        "baudRate": { "type": "integer" },
                        "dataBits": { "type": "integer" },
                        "parity": { "type": "string", "enum": ["none", "even", "odd"] },
                        "stopBits": { "type": "integer" },
                        "timeoutMs": { "type": "integer" },
                        "retries": { "type": "integer" },
                        "interFrameDelayMs": { "type": "integer" },
                        "autoReconnect": { "type": "boolean" }
                    },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "session_connect",
            description: "Connect an existing Modbus session link.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "sessionId": { "type": "string" } },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "session_disconnect",
            description: "Disconnect a Modbus session link (stops communication with the device).",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "sessionId": { "type": "string" } },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "session_delete",
            description: "Delete a Modbus session and its read definitions from the workspace.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "sessionId": { "type": "string" } },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "session_set_polling",
            description: "Enable or disable periodic polling of a Modbus session.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "enabled": { "type": "boolean" }
                    },
                    "required": ["sessionId", "enabled"]
                })
            },
        },
        ToolDef {
            name: "session_read_once",
            description: "Trigger a single read of a definition and return the latest register snapshot (values/timeout/error).",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "definitionId": { "type": "string" },
                        "timeoutMs": { "type": "integer", "minimum": 500, "maximum": 30000 }
                    },
                    "required": ["sessionId", "definitionId"]
                })
            },
        },
        ToolDef {
            name: "register_write",
            description: "Write a single register/coil value through an existing definition (Modbus FC05/06/0F/10).",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "definitionId": { "type": "string" },
                        "address": { "type": "integer", "minimum": 0, "maximum": 65535 },
                        "value": { "type": "string" }
                    },
                    "required": ["sessionId", "definitionId", "address", "value"]
                })
            },
        },
        ToolDef {
            name: "register_write_custom",
            description: "Write custom Modbus values (FC05/06/0F/10) without a definition.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "definitionId": { "type": "string" },
                        "input": {
                            "type": "object",
                            "properties": {
                                "slaveId": { "type": "integer" },
                                "functionCode": { "type": "integer", "enum": [5, 6, 15, 16] },
                                "address": { "type": "integer" },
                                "values": { "type": "array", "items": { "type": "string" } }
                            },
                            "required": ["slaveId", "functionCode", "address", "values"]
                        }
                    },
                    "required": ["sessionId", "input"]
                })
            },
        },
        ToolDef {
            name: "definition_create",
            description: "Create a read definition (FC01-04) on a Modbus session.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "input": definition_input_schema()
                    },
                    "required": ["sessionId", "input"]
                })
            },
        },
        ToolDef {
            name: "definition_update",
            description: "Update an existing read definition (FC01-04) on a Modbus session.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "definitionId": { "type": "string" },
                        "input": definition_input_schema()
                    },
                    "required": ["sessionId", "definitionId", "input"]
                })
            },
        },
        ToolDef {
            name: "definition_delete",
            description: "Delete a read definition from a Modbus session.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "definitionId": { "type": "string" }
                    },
                    "required": ["sessionId", "definitionId"]
                })
            },
        },
        ToolDef {
            name: "definition_set_enabled",
            description: "Enable or disable one read definition.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "definitionId": { "type": "string" },
                        "enabled": { "type": "boolean" }
                    },
                    "required": ["sessionId", "definitionId", "enabled"]
                })
            },
        },
        ToolDef {
            name: "debug_start",
            description: "Enter raw debug terminal mode on a connected session (polling must be stopped).",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "sessionId": { "type": "string" } },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "debug_stop",
            description: "Stop raw debug terminal mode on a session.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "sessionId": { "type": "string" } },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "debug_send",
            description: "Send raw bytes (ascii or hex) over a session in debug mode.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "input": {
                            "type": "object",
                            "properties": {
                                "data": { "type": "string" },
                                "mode": { "type": "string", "enum": ["ascii", "hex"] },
                                "appendCr": { "type": "boolean" },
                                "appendLf": { "type": "boolean" }
                            },
                            "required": ["data", "mode"]
                        }
                    },
                    "required": ["sessionId", "input"]
                })
            },
        },
        ToolDef {
            name: "slave_write_value",
            description: "Set a simulated slave register value on a slave simulator session.",
            feature: ToolFeature::Workspace,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "input": {
                            "type": "object",
                            "properties": {
                                "address": { "type": "integer" },
                                "dataType": { "type": "string" },
                                "byteOrder": { "type": "string" },
                                "value": { "type": "string" }
                            },
                            "required": ["address", "dataType", "byteOrder", "value"]
                        }
                    },
                    "required": ["sessionId", "input"]
                })
            },
        },
    ]
}
