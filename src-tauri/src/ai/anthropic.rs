//! Anthropic Messages API compatibility (used by Anthropic-compatible proxies
//! such as OpenCode's `ANTHROPIC_BASE_URL` endpoint).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use uuid::Uuid;

use super::provider::{ChatMessage, ChatToolCall};
use super::redact::safe_text;

pub const ANTHROPIC_VERSION: &str = "2023-06-01";
pub const DEFAULT_MAX_TOKENS: u32 = 16384;
/// Upper bound used when auto-escalating the output budget for reasoning models.
pub const MAX_AUTO_MAX_TOKENS: u32 = 32768;

/// Normalize a Claude Code style `ANTHROPIC_BASE_URL` into the `/v1/messages`
/// endpoint (e.g. `https://opencode.ai/inference/go` ->
/// `https://opencode.ai/inference/go/v1/messages`).
pub fn normalize_endpoint(base_url: &str) -> Result<String, String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("未配置 LLM Base URL（设置 → AI 助手）".to_owned());
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("LLM Base URL 必须以 http:// 或 https:// 开头".to_owned());
    }
    if trimmed.ends_with("/v1/messages") {
        return Ok(trimmed.to_owned());
    }
    if trimmed.ends_with("/v1") {
        return Ok(format!("{trimmed}/messages"));
    }
    Ok(format!("{trimmed}/v1/messages"))
}

fn tool_result_block(tool_call_id: &str, content: &str) -> Value {
    json!({
        "type": "tool_result",
        "tool_use_id": if tool_call_id.is_empty() { "unknown" } else { tool_call_id },
        "content": content,
    })
}

fn convert_tool(tool: &Value) -> Option<Value> {
    if let Some(function) = tool.get("function") {
        let name = function.get("name")?.as_str()?.to_owned();
        let description = function
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let input_schema = function
            .get("parameters")
            .cloned()
            .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
        return Some(json!({
            "name": name,
            "description": description,
            "input_schema": input_schema,
        }));
    }
    tool.get("input_schema").is_some().then(|| tool.clone())
}

/// Convert internal messages + OpenAI-style tool descriptors into an Anthropic
/// Messages API request body.
pub fn build_request_body(
    model: &str,
    max_tokens: u32,
    messages: &[ChatMessage],
    tools: &[Value],
) -> Value {
    let mut system_parts: Vec<String> = Vec::new();
    let mut api_messages: Vec<Value> = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();

    let flush_tool_results = |pending: &mut Vec<Value>, target: &mut Vec<Value>| {
        if !pending.is_empty() {
            target.push(json!({
                "role": "user",
                "content": std::mem::take(pending),
            }));
        }
    };

    for message in messages {
        match message.role.as_str() {
            "system" => {
                if !message.content.trim().is_empty() {
                    system_parts.push(message.content.clone());
                }
            }
            "tool" => {
                let id = message.tool_call_id.clone().unwrap_or_default();
                pending_tool_results.push(tool_result_block(&id, &message.content));
            }
            "user" => {
                flush_tool_results(&mut pending_tool_results, &mut api_messages);
                if !message.images.is_empty() {
                    let mut blocks: Vec<Value> = message
                        .images
                        .iter()
                        .map(|image| {
                            json!({
                                "type": "image",
                                "source": {
                                    "type": "base64",
                                    "media_type": image.media_type,
                                    "data": image.data_base64,
                                }
                            })
                        })
                        .collect();
                    if !message.content.is_empty() {
                        blocks.push(json!({ "type": "text", "text": message.content }));
                    }
                    api_messages.push(json!({ "role": "user", "content": blocks }));
                } else if !message.content.is_empty() {
                    api_messages.push(json!({
                        "role": "user",
                        "content": message.content,
                    }));
                }
            }
            "assistant" => {
                flush_tool_results(&mut pending_tool_results, &mut api_messages);
                if message.tool_calls.is_empty() {
                    if !message.content.trim().is_empty() {
                        api_messages.push(json!({
                            "role": "assistant",
                            "content": message.content,
                        }));
                    }
                    continue;
                }
                let mut blocks: Vec<Value> = Vec::new();
                if !message.content.trim().is_empty() {
                    blocks.push(json!({ "type": "text", "text": message.content }));
                }
                for call in &message.tool_calls {
                    let parsed = serde_json::from_str::<Value>(&call.arguments)
                        .ok()
                        .filter(Value::is_object)
                        .unwrap_or_else(|| json!({}));
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": call.id,
                        "name": call.name,
                        "input": parsed,
                    }));
                }
                if !blocks.is_empty() {
                    api_messages.push(json!({
                        "role": "assistant",
                        "content": blocks,
                    }));
                }
            }
            _ => {}
        }
    }
    flush_tool_results(&mut pending_tool_results, &mut api_messages);

    let mut body = json!({
        "model": model,
        "max_tokens": max_tokens.max(1),
        "messages": api_messages,
        "stream": true,
    });
    if !system_parts.is_empty() {
        body["system"] = json!(system_parts.join("\n\n"));
    }
    let anthropic_tools: Vec<Value> = tools.iter().filter_map(convert_tool).collect();
    if !anthropic_tools.is_empty() {
        body["tools"] = Value::Array(anthropic_tools);
    }
    body
}

#[derive(Default)]
struct ToolBlock {
    id: String,
    name: String,
    input_json: String,
}

#[derive(Default)]
pub struct StreamAccumulator {
    content: String,
    blocks: BTreeMap<usize, ToolBlock>,
    done: bool,
    finish_reason: Option<String>,
    reasoning_chars: usize,
}

impl StreamAccumulator {
    pub fn apply(
        &mut self,
        value: &Value,
        on_delta: &mut dyn FnMut(&str),
        on_reasoning: &mut dyn FnMut(&str),
    ) -> Result<bool, String> {
        match value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "content_block_start" => {
                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(block) = value.get("content_block") {
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            if let Some(text) = block.get("text").and_then(Value::as_str)
                                && !text.is_empty()
                            {
                                self.content.push_str(text);
                                on_delta(text);
                            }
                        }
                        Some("thinking") => {
                            if let Some(text) = block.get("thinking").and_then(Value::as_str)
                                && !text.is_empty()
                            {
                                self.reasoning_chars += text.chars().count();
                                on_reasoning(text);
                            }
                        }
                        Some("tool_use") => {
                            let mut input_json = String::new();
                            if let Some(input) = block.get("input")
                                && input
                                    .as_object()
                                    .map(|map| !map.is_empty())
                                    .unwrap_or(false)
                            {
                                input_json = input.to_string();
                            }
                            self.blocks.insert(
                                index,
                                ToolBlock {
                                    id: block
                                        .get("id")
                                        .and_then(Value::as_str)
                                        .unwrap_or_default()
                                        .to_owned(),
                                    name: block
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .unwrap_or_default()
                                        .to_owned(),
                                    input_json,
                                },
                            );
                        }
                        _ => {}
                    }
                }
            }
            "content_block_delta" => {
                let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(delta) = value.get("delta") {
                    match delta.get("type").and_then(Value::as_str) {
                        Some("text_delta") => {
                            if let Some(text) = delta.get("text").and_then(Value::as_str)
                                && !text.is_empty()
                            {
                                self.content.push_str(text);
                                on_delta(text);
                            }
                        }
                        Some("input_json_delta") => {
                            if let Some(partial) = delta.get("partial_json").and_then(Value::as_str)
                                && let Some(block) = self.blocks.get_mut(&index)
                            {
                                block.input_json.push_str(partial);
                            }
                        }
                        Some("thinking_delta") => {
                            if let Some(text) = delta.get("thinking").and_then(Value::as_str)
                                && !text.is_empty()
                            {
                                self.reasoning_chars += text.chars().count();
                                on_reasoning(text);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "message_delta" => {
                if let Some(reason) = value
                    .get("delta")
                    .and_then(|delta| delta.get("stop_reason"))
                    .and_then(Value::as_str)
                    .filter(|reason| !reason.is_empty())
                {
                    self.finish_reason = Some(reason.to_owned());
                }
            }
            "message_stop" => {
                self.done = true;
            }
            "error" => {
                let detail = value.get("error").cloned().unwrap_or(Value::Null);
                return Err(format!(
                    "Anthropic 流返回错误: {}",
                    safe_text(&detail.to_string(), 600)
                ));
            }
            _ => {}
        }
        Ok(self.done)
    }

    pub fn finish(self) -> ChatMessage {
        let tool_calls = self
            .blocks
            .into_values()
            .filter(|block| !block.name.is_empty())
            .map(|block| ChatToolCall {
                id: if block.id.is_empty() {
                    format!("call_{}", Uuid::new_v4().simple())
                } else {
                    block.id
                },
                name: block.name,
                arguments: if block.input_json.trim().is_empty() {
                    "{}".to_owned()
                } else {
                    block.input_json
                },
            })
            .collect();
        ChatMessage {
            role: "assistant".to_owned(),
            content: self.content,
            tool_calls,
            tool_call_id: None,
            name: None,
            finish_reason: self.finish_reason,
            reasoning_chars: self.reasoning_chars,
            images: Vec::new(),
        }
    }
}

/// Returns `Ok(true)` when the message has finished (`message_stop`).
pub fn process_sse_line(
    raw_line: &str,
    accumulator: &mut StreamAccumulator,
    on_delta: &mut dyn FnMut(&str),
    on_reasoning: &mut dyn FnMut(&str),
) -> Result<bool, String> {
    let line = raw_line.trim();
    if line.is_empty() || line.starts_with(':') {
        return Ok(false);
    }
    let Some(data) = line.strip_prefix("data:") else {
        return Ok(false);
    };
    let data = data.trim();
    if data.is_empty() {
        return Ok(false);
    }
    if data == "[DONE]" {
        return Ok(true);
    }
    let Ok(value) = serde_json::from_str::<Value>(data) else {
        return Ok(false);
    };
    accumulator.apply(&value, on_delta, on_reasoning)
}

/// Parse a non-streaming Anthropic Messages API response.
pub fn parse_non_stream(
    text: &str,
    on_delta: &mut dyn FnMut(&str),
    on_reasoning: &mut dyn FnMut(&str),
) -> Result<ChatMessage, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| {
        format!(
            "Anthropic 响应不是有效 JSON: {error} | {}",
            safe_text(text.trim(), 400)
        )
    })?;
    if let Some(error) = value.get("error") {
        return Err(format!(
            "Anthropic 返回错误: {}",
            safe_text(&error.to_string(), 600)
        ));
    }
    let blocks = value
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| "Anthropic 响应缺少 content 数组".to_owned())?;
    let mut content = String::new();
    let mut tool_calls = Vec::new();
    let mut reasoning_chars = 0usize;
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(part) = block.get("text").and_then(Value::as_str) {
                    content.push_str(part);
                    if !part.is_empty() {
                        on_delta(part);
                    }
                }
            }
            Some("thinking") => {
                if let Some(part) = block.get("thinking").and_then(Value::as_str)
                    && !part.is_empty()
                {
                    reasoning_chars += part.chars().count();
                    on_reasoning(part);
                }
            }
            Some("tool_use") => {
                let name = block
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                let id = block
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("call_{}", Uuid::new_v4().simple()));
                let arguments = block
                    .get("input")
                    .filter(|input| !input.is_null())
                    .map(Value::to_string)
                    .unwrap_or_else(|| "{}".to_owned());
                tool_calls.push(ChatToolCall {
                    id,
                    name: name.to_owned(),
                    arguments,
                });
            }
            _ => {}
        }
    }
    let finish_reason = value
        .get("stop_reason")
        .and_then(Value::as_str)
        .filter(|reason| !reason.is_empty())
        .map(str::to_owned);
    Ok(ChatMessage {
        role: "assistant".to_owned(),
        content,
        tool_calls,
        tool_call_id: None,
        name: None,
        finish_reason,
        reasoning_chars,
        images: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_claude_code_base_urls() {
        assert_eq!(
            normalize_endpoint("https://opencode.ai/inference/go").expect("opencode"),
            "https://opencode.ai/inference/go/v1/messages"
        );
        assert_eq!(
            normalize_endpoint("https://api.anthropic.com/").expect("anthropic"),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            normalize_endpoint("https://proxy.example.com/v1").expect("v1"),
            "https://proxy.example.com/v1/messages"
        );
        assert_eq!(
            normalize_endpoint("https://proxy.example.com/v1/messages").expect("full"),
            "https://proxy.example.com/v1/messages"
        );
        assert!(normalize_endpoint("").is_err());
    }

    #[test]
    fn converts_messages_tools_and_tool_results() {
        let messages = vec![
            ChatMessage::system("system prompt"),
            ChatMessage::user("展厅主机时间不对"),
            ChatMessage {
                role: "assistant".to_owned(),
                content: "先检查一下".to_owned(),
                tool_calls: vec![
                    ChatToolCall {
                        id: "toolu_1".to_owned(),
                        name: "ssh_execute".to_owned(),
                        arguments: r#"{"target":"展厅主机","command":"date"}"#.to_owned(),
                    },
                    ChatToolCall {
                        id: "toolu_2".to_owned(),
                        name: "ssh_targets".to_owned(),
                        arguments: "{}".to_owned(),
                    },
                ],
                tool_call_id: None,
                name: None,
                finish_reason: None,
                reasoning_chars: 0,
                images: Vec::new(),
            },
            ChatMessage::tool("toolu_1", "ssh_execute", r#"{"stdout":"ok"}"#),
            ChatMessage::tool("toolu_2", "ssh_targets", "{}"),
        ];
        let tools = vec![json!({
            "type": "function",
            "function": {
                "name": "ssh_execute",
                "description": "run command",
                "parameters": {"type": "object", "properties": {"command": {"type": "string"}}}
            }
        })];
        let body = build_request_body("deepseek-v4.1-flash", 4096, &messages, &tools);
        assert_eq!(body["model"], "deepseek-v4.1-flash");
        assert_eq!(body["max_tokens"], 4096);
        assert_eq!(body["system"], "system prompt");
        assert_eq!(body["stream"], true);
        let api_messages = body["messages"].as_array().expect("messages");
        assert_eq!(api_messages.len(), 3);
        assert_eq!(api_messages[0]["role"], "user");
        assert_eq!(api_messages[1]["role"], "assistant");
        assert_eq!(api_messages[1]["content"][0]["type"], "text");
        assert_eq!(api_messages[1]["content"][1]["type"], "tool_use");
        assert_eq!(api_messages[1]["content"][1]["input"]["target"], "展厅主机");
        // Two consecutive tool results are merged into one user message.
        assert_eq!(api_messages[2]["role"], "user");
        assert_eq!(api_messages[2]["content"][0]["type"], "tool_result");
        assert_eq!(api_messages[2]["content"][0]["tool_use_id"], "toolu_1");
        assert_eq!(body["tools"][0]["name"], "ssh_execute");
        assert!(body["tools"][0]["input_schema"]["properties"]["command"].is_object());
    }

    #[test]
    fn accumulates_streamed_anthropic_events() {
        let mut accumulator = StreamAccumulator::default();
        let mut deltas = String::new();
        let mut reasoning = String::new();
        let mut on_delta = |text: &str| deltas.push_str(text);
        let mut on_reasoning = |text: &str| reasoning.push_str(text);
        let events = [
            json!({"type":"message_start","message":{"id":"msg_1"}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"正在"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"检查"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"ssh_execute","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"target\":"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"展厅主机\"}"}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
            json!({"type":"message_stop"}),
        ];
        let mut done = false;
        for event in &events {
            done = accumulator
                .apply(event, &mut on_delta, &mut on_reasoning)
                .expect("apply event");
        }
        assert!(done);
        let message = accumulator.finish();
        assert_eq!(deltas, "正在检查");
        assert_eq!(message.content, "正在检查");
        assert_eq!(message.tool_calls.len(), 1);
        assert_eq!(message.tool_calls[0].id, "toolu_1");
        assert_eq!(message.tool_calls[0].name, "ssh_execute");
        assert_eq!(message.tool_calls[0].arguments, r#"{"target":"展厅主机"}"#);
    }

    #[test]
    fn tracks_thinking_and_stop_reason_for_empty_response_diagnostics() {
        let mut accumulator = StreamAccumulator::default();
        let mut deltas = String::new();
        let mut reasoning = String::new();
        let mut on_delta = |text: &str| deltas.push_str(text);
        let mut on_reasoning = |text: &str| reasoning.push_str(text);
        let events = [
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"先分析问题"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"}}),
            json!({"type":"message_stop"}),
        ];
        for event in &events {
            let _ = accumulator
                .apply(event, &mut on_delta, &mut on_reasoning)
                .expect("apply");
        }
        let message = accumulator.finish();
        assert!(message.content.is_empty());
        assert!(message.tool_calls.is_empty());
        assert_eq!(message.finish_reason.as_deref(), Some("max_tokens"));
        assert_eq!(message.reasoning_chars, 5);
        assert_eq!(reasoning, "先分析问题");
        let error = super::super::provider::empty_response_error(
            super::super::provider::ProviderProtocol::Anthropic,
            &message,
        );
        assert!(error.contains("finish_reason=max_tokens"));
        assert!(error.contains("reasoning_chars=5"));
    }

    #[test]
    fn parses_non_stream_anthropic_response() {
        let body = r#"{
            "type": "message",
            "role": "assistant",
            "content": [
                {"type": "text", "text": "结论"},
                {"type": "tool_use", "id": "toolu_9", "name": "ssh_execute", "input": {"command": "id"}}
            ],
            "stop_reason": "tool_use"
        }"#;
        let mut streamed = String::new();
        let mut on_delta = |text: &str| streamed.push_str(text);
        let mut on_reasoning = |_: &str| {};
        let message = parse_non_stream(body, &mut on_delta, &mut on_reasoning).expect("parse");
        assert_eq!(streamed, "结论");
        assert_eq!(message.content, "结论");
        assert_eq!(message.tool_calls[0].id, "toolu_9");
        assert_eq!(message.tool_calls[0].arguments, r#"{"command":"id"}"#);
    }

    #[test]
    fn converts_user_images_to_anthropic_blocks() {
        let messages = vec![super::super::provider::ChatMessage::user_with_images(
            "截图如下",
            vec![super::super::provider::ChatImage {
                media_type: "image/png".to_owned(),
                data_base64: "iVBORw==".to_owned(),
            }],
        )];
        let body = build_request_body("deepseek-v4.1-flash", 1024, &messages, &[]);
        let blocks = body["messages"][0]["content"].as_array().expect("blocks");
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["type"], "image");
        assert_eq!(blocks[0]["source"]["type"], "base64");
        assert_eq!(blocks[0]["source"]["media_type"], "image/png");
        assert_eq!(blocks[0]["source"]["data"], "iVBORw==");
        assert_eq!(blocks[1]["type"], "text");
        assert_eq!(blocks[1]["text"], "截图如下");
    }
}
