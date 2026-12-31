//! Native Ollama API support: `/api/chat` NDJSON streaming with tool calls and
//! thinking, plus `/api/tags` model listing and `/api/pull` model download.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::provider::{ChatMessage, ChatToolCall};
use super::redact::safe_text;

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434";

fn validate_base(base_url: &str) -> Result<&str, String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    let trimmed = if trimmed.is_empty() {
        DEFAULT_BASE_URL
    } else {
        trimmed
    };
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("LLM Base URL 必须以 http:// 或 https:// 开头".to_owned());
    }
    Ok(trimmed)
}

/// Normalize an Ollama Base URL into the `/api/chat` endpoint. Accepts the bare
/// server root (`http://127.0.0.1:11434`), `/api`, `/v1`, `/api/chat` or the
/// OpenAI-compatible `/v1/chat/completions` URL.
pub fn normalize_endpoint(base_url: &str) -> Result<String, String> {
    let mut trimmed = validate_base(base_url)?.to_owned();
    if trimmed.ends_with("/api/chat") {
        return Ok(trimmed);
    }
    for suffix in [
        "/v1/chat/completions",
        "/api/tags",
        "/api/pull",
        "/api",
        "/v1",
    ] {
        if let Some(base) = trimmed.strip_suffix(suffix) {
            trimmed = base.to_owned();
            break;
        }
    }
    Ok(format!("{}/api/chat", trimmed.trim_end_matches('/')))
}

/// Derive the Ollama server root (used for `/api/tags` and `/api/pull`).
pub fn resolve_root(base_url: &str) -> Result<String, String> {
    let mut trimmed = validate_base(base_url)?.to_owned();
    for suffix in [
        "/api/chat",
        "/api/tags",
        "/api/pull",
        "/v1/chat/completions",
        "/api",
        "/v1",
    ] {
        if let Some(base) = trimmed.strip_suffix(suffix) {
            trimmed = base.to_owned();
            break;
        }
    }
    Ok(trimmed.trim_end_matches('/').to_owned())
}

fn parse_arguments(arguments: &str) -> Value {
    let trimmed = arguments.trim();
    if trimmed.is_empty() {
        return json!({});
    }
    serde_json::from_str::<Value>(trimmed)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn convert_tool_call(call: &ChatToolCall) -> Value {
    let mut entry = json!({
        "function": {
            "name": call.name,
            "arguments": parse_arguments(&call.arguments),
        }
    });
    if !call.id.trim().is_empty() {
        entry["id"] = json!(call.id);
    }
    entry
}

/// Build an Ollama `/api/chat` request body from internal messages and the
/// OpenAI-style tool descriptors used by the unified tool registry.
pub fn build_request_body(
    model: &str,
    messages: &[ChatMessage],
    tools: &[Value],
    max_tokens: Option<u32>,
) -> Value {
    let mut api_messages: Vec<Value> = Vec::new();
    for message in messages {
        match message.role.as_str() {
            "system" => {
                if !message.content.trim().is_empty() {
                    api_messages.push(json!({
                        "role": "system",
                        "content": message.content,
                    }));
                }
            }
            "user" => {
                let mut entry = json!({
                    "role": "user",
                    "content": message.content,
                });
                if !message.images.is_empty() {
                    let images: Vec<&str> = message
                        .images
                        .iter()
                        .map(|image| image.data_base64.as_str())
                        .collect();
                    entry["images"] = json!(images);
                }
                api_messages.push(entry);
            }
            "assistant" => {
                let mut entry = json!({
                    "role": "assistant",
                    "content": message.content,
                });
                if !message.tool_calls.is_empty() {
                    let calls: Vec<Value> =
                        message.tool_calls.iter().map(convert_tool_call).collect();
                    entry["tool_calls"] = Value::Array(calls);
                }
                api_messages.push(entry);
            }
            "tool" => {
                let mut entry = json!({
                    "role": "tool",
                    "content": message.content,
                });
                if let Some(name) = message
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                {
                    entry["tool_name"] = json!(name);
                }
                api_messages.push(entry);
            }
            _ => {}
        }
    }

    let mut body = json!({
        "model": model,
        "messages": api_messages,
        "stream": true,
    });
    if let Some(max_tokens) = max_tokens.filter(|value| *value > 0) {
        body["options"] = json!({ "num_predict": max_tokens });
    }
    if !tools.is_empty() {
        body["tools"] = Value::Array(tools.to_vec());
    }
    body
}

fn map_done_reason(reason: &str) -> String {
    match reason {
        "length" => "length".to_owned(),
        "stop" => "stop".to_owned(),
        other => other.to_owned(),
    }
}

#[derive(Default)]
struct PendingCall {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
pub struct StreamAccumulator {
    content: String,
    tool_calls: BTreeMap<usize, PendingCall>,
    finish_reason: Option<String>,
    reasoning_chars: usize,
    done: bool,
}

impl StreamAccumulator {
    /// Apply one NDJSON object (a streamed chunk or a complete non-stream
    /// response). Returns `Ok(true)` when the response is done.
    pub fn apply(
        &mut self,
        value: &Value,
        on_delta: &mut dyn FnMut(&str),
        on_reasoning: &mut dyn FnMut(&str),
    ) -> Result<bool, String> {
        if let Some(error) = value.get("error").filter(|error| !error.is_null()) {
            let detail = error
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| error.to_string());
            if !detail.trim().is_empty() {
                return Err(format!("Ollama 返回错误: {}", safe_text(&detail, 600)));
            }
        }
        if let Some(message) = value.get("message") {
            if let Some(text) = message.get("content").and_then(Value::as_str)
                && !text.is_empty()
            {
                self.content.push_str(text);
                on_delta(text);
            }
            for key in ["thinking", "reasoning"] {
                if let Some(text) = message.get(key).and_then(Value::as_str)
                    && !text.is_empty()
                {
                    self.reasoning_chars += text.chars().count();
                    on_reasoning(text);
                }
            }
            if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
                for (position, call) in calls.iter().enumerate() {
                    let index = call
                        .get("index")
                        .and_then(Value::as_u64)
                        .map(|value| value as usize)
                        .unwrap_or(position);
                    let entry = self.tool_calls.entry(index).or_default();
                    if let Some(id) = call.get("id").and_then(Value::as_str)
                        && !id.is_empty()
                    {
                        entry.id = id.to_owned();
                    }
                    if let Some(function) = call.get("function") {
                        if let Some(name) = function
                            .get("name")
                            .and_then(Value::as_str)
                            .filter(|name| !name.is_empty())
                        {
                            entry.name = name.to_owned();
                        }
                        match function.get("arguments") {
                            Some(Value::String(text)) => entry.arguments.push_str(text),
                            Some(other) if !other.is_null() => {
                                entry.arguments = other.to_string();
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if let Some(reason) = value
            .get("done_reason")
            .and_then(Value::as_str)
            .filter(|reason| !reason.is_empty())
        {
            self.finish_reason = Some(map_done_reason(reason));
        }
        if value.get("done").and_then(Value::as_bool).unwrap_or(false) {
            self.done = true;
            if self.finish_reason.is_none() {
                self.finish_reason = Some("stop".to_owned());
            }
        }
        Ok(self.done)
    }

    pub fn finish(self) -> ChatMessage {
        let tool_calls = self
            .tool_calls
            .into_values()
            .filter(|call| !call.name.is_empty())
            .map(|call| ChatToolCall {
                id: if call.id.is_empty() {
                    format!("call_{}", Uuid::new_v4().simple())
                } else {
                    call.id
                },
                name: call.name,
                arguments: if call.arguments.trim().is_empty() {
                    "{}".to_owned()
                } else {
                    call.arguments
                },
            })
            .collect::<Vec<_>>();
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

/// Parse one NDJSON line from an Ollama stream. Returns `Ok(true)` when done.
pub fn process_stream_line(
    raw_line: &str,
    accumulator: &mut StreamAccumulator,
    on_delta: &mut dyn FnMut(&str),
    on_reasoning: &mut dyn FnMut(&str),
) -> Result<bool, String> {
    let line = raw_line.trim();
    if line.is_empty() {
        return Ok(false);
    }
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Ok(false);
    };
    accumulator.apply(&value, on_delta, on_reasoning)
}

/// Parse a complete (non-streamed) Ollama `/api/chat` response.
pub fn parse_non_stream(
    text: &str,
    on_delta: &mut dyn FnMut(&str),
    on_reasoning: &mut dyn FnMut(&str),
) -> Result<ChatMessage, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| {
        format!(
            "Ollama 响应不是有效 JSON: {error} | {}",
            safe_text(text.trim(), 400)
        )
    })?;
    let mut accumulator = StreamAccumulator::default();
    accumulator.apply(&value, on_delta, on_reasoning)?;
    Ok(accumulator.finish())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaModelDto {
    pub name: String,
    pub size: u64,
    pub modified_at: String,
    pub parameter_size: Option<String>,
    pub quantization_level: Option<String>,
}

fn model_list(value: &Value) -> Vec<OllamaModelDto> {
    let mut models: Vec<OllamaModelDto> = value
        .get("models")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = item
                        .get("name")
                        .or_else(|| item.get("model"))
                        .and_then(Value::as_str)?
                        .trim()
                        .to_owned();
                    if name.is_empty() {
                        return None;
                    }
                    let details = item.get("details");
                    Some(OllamaModelDto {
                        name,
                        size: item.get("size").and_then(Value::as_u64).unwrap_or(0),
                        modified_at: item
                            .get("modified_at")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        parameter_size: details
                            .and_then(|details| details.get("parameter_size"))
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        quantization_level: details
                            .and_then(|details| details.get("quantization_level"))
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    models.sort_by_key(|left| left.name.to_lowercase());
    models
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|error| format!("创建 Ollama HTTP 客户端失败: {error}"))
}

fn with_auth(request: reqwest::RequestBuilder, api_key: &str) -> reqwest::RequestBuilder {
    let key = api_key.trim();
    if key.is_empty() {
        request
    } else {
        request.bearer_auth(key)
    }
}

pub fn status_error(text: &str, status: u16) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(text)
        && let Some(error) = value.get("error").and_then(Value::as_str)
        && !error.trim().is_empty()
    {
        return format!(
            "Ollama 返回 HTTP {status}: {}",
            safe_text(error.trim(), 600)
        );
    }
    format!("Ollama 返回 HTTP {status}: {}", safe_text(text.trim(), 600))
}

pub async fn list_models(base_url: &str, api_key: &str) -> Result<Vec<OllamaModelDto>, String> {
    let root = resolve_root(base_url)?;
    let url = format!("{root}/api/tags");
    let request = with_auth(
        http_client()?.get(&url).timeout(Duration::from_secs(10)),
        api_key,
    );
    let response = request
        .send()
        .await
        .map_err(|error| format!("连接 Ollama 失败（{url}）：{error}"))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(status_error(&text, status.as_u16()));
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("Ollama 响应不是有效 JSON: {error}"))?;
    Ok(model_list(&value))
}

pub async fn pull_model(base_url: &str, api_key: &str, model: &str) -> Result<(), String> {
    let name = model.trim();
    if name.is_empty() {
        return Err("请先填写要拉取的模型名称".to_owned());
    }
    let root = resolve_root(base_url)?;
    let url = format!("{root}/api/pull");
    let request = with_auth(
        http_client()?
            .post(&url)
            .timeout(Duration::from_secs(30 * 60))
            .json(&json!({ "name": name, "stream": false })),
        api_key,
    );
    let response = request
        .send()
        .await
        .map_err(|error| format!("连接 Ollama 失败（{url}）：{error}"))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(status_error(&text, status.as_u16()));
    }
    if let Ok(value) = serde_json::from_str::<Value>(&text)
        && let Some(error) = value.get("error").and_then(Value::as_str)
        && !error.trim().is_empty()
    {
        return Err(format!("拉取模型失败: {}", safe_text(error.trim(), 500)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::provider::ChatImage;

    #[test]
    fn normalizes_ollama_endpoints() {
        assert_eq!(
            normalize_endpoint("").expect("default"),
            "http://127.0.0.1:11434/api/chat"
        );
        assert_eq!(
            normalize_endpoint("http://localhost:11434/").expect("root"),
            "http://localhost:11434/api/chat"
        );
        assert_eq!(
            normalize_endpoint("http://localhost:11434/v1").expect("openai compat"),
            "http://localhost:11434/api/chat"
        );
        assert_eq!(
            normalize_endpoint("http://localhost:11434/api/chat").expect("already"),
            "http://localhost:11434/api/chat"
        );
        assert_eq!(
            resolve_root("http://localhost:11434/v1/chat/completions").expect("root"),
            "http://localhost:11434"
        );
        assert!(normalize_endpoint("localhost:11434").is_err());
    }

    #[test]
    fn builds_native_chat_request_body() {
        let mut assistant = ChatMessage {
            role: "assistant".to_owned(),
            content: String::new(),
            tool_calls: vec![ChatToolCall {
                id: "call_1".to_owned(),
                name: "ssh_targets".to_owned(),
                arguments: "{\"filter\":\"展厅\"}".to_owned(),
            }],
            ..Default::default()
        };
        assistant.tool_call_id = None;
        let messages = vec![
            ChatMessage::system("你是助手"),
            ChatMessage::user_with_images(
                "看看截图",
                vec![ChatImage {
                    media_type: "image/png".to_owned(),
                    data_base64: "iVBORw==".to_owned(),
                }],
            ),
            assistant,
            ChatMessage::tool("call_1", "ssh_targets", "{\"targets\":[]}"),
        ];
        let tools = vec![json!({
            "type": "function",
            "function": { "name": "ssh_targets", "description": "list", "parameters": { "type": "object" } }
        })];
        let body = build_request_body("qwen2.5:7b", &messages, &tools, Some(1024));
        assert_eq!(body["model"], "qwen2.5:7b");
        assert_eq!(body["stream"], true);
        assert_eq!(body["options"]["num_predict"], 1024);
        assert_eq!(body["tools"][0]["function"]["name"], "ssh_targets");
        assert_eq!(
            body["messages"][0],
            json!({ "role": "system", "content": "你是助手" })
        );
        assert_eq!(body["messages"][1]["images"][0], "iVBORw==");
        assert_eq!(
            body["messages"][2]["tool_calls"][0]["function"]["arguments"],
            json!({ "filter": "展厅" })
        );
        assert_eq!(body["messages"][3]["role"], "tool");
        assert_eq!(body["messages"][3]["tool_name"], "ssh_targets");

        let no_options = build_request_body("llama3", &messages, &[], None);
        assert!(no_options.get("options").is_none());
        assert!(no_options.get("tools").is_none());
    }

    #[test]
    fn parses_streamed_text_thinking_and_tool_calls() {
        let mut accumulator = StreamAccumulator::default();
        let mut deltas = String::new();
        let mut reasoning = String::new();
        let lines = [
            json!({"message":{"role":"assistant","content":"正在","thinking":"先看看"},"done":false}),
            json!({"message":{"role":"assistant","content":"检查","thinking":"再调用工具"},"done":false}),
            json!({"message":{"role":"assistant","content":"","tool_calls":[{"function":{"name":"workspace_snapshot","arguments":{"detail":"full"}}}]},"done":false}),
            json!({"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop"}),
        ];
        let mut done = false;
        for line in &lines {
            let mut on_delta = |text: &str| deltas.push_str(text);
            let mut on_reasoning = |text: &str| reasoning.push_str(text);
            done = accumulator
                .apply(line, &mut on_delta, &mut on_reasoning)
                .expect("chunk");
        }
        assert!(done);
        let message = accumulator.finish();
        assert_eq!(deltas, "正在检查");
        assert_eq!(reasoning, "先看看再调用工具");
        assert_eq!(message.content, "正在检查");
        assert_eq!(message.reasoning_chars, 8);
        assert_eq!(message.finish_reason.as_deref(), Some("stop"));
        assert_eq!(message.tool_calls.len(), 1);
        assert_eq!(message.tool_calls[0].name, "workspace_snapshot");
        assert_eq!(message.tool_calls[0].arguments, "{\"detail\":\"full\"}");
        assert!(message.tool_calls[0].id.starts_with("call_"));
    }

    #[test]
    fn parses_non_stream_and_errors() {
        let body = r#"{
            "model": "qwen2.5:7b",
            "message": {
                "role": "assistant",
                "content": "完成",
                "tool_calls": [{
                    "function": {"name": "ssh_list", "arguments": {}}
                }]
            },
            "done": true,
            "done_reason": "length"
        }"#;
        let mut on_reasoning = |_: &str| {};
        let message = parse_non_stream(body, &mut |_: &str| {}, &mut on_reasoning).expect("parse");
        assert_eq!(message.content, "完成");
        assert_eq!(message.finish_reason.as_deref(), Some("length"));
        assert_eq!(message.tool_calls.len(), 1);
        assert_eq!(message.tool_calls[0].name, "ssh_list");

        let error = parse_non_stream(
            r#"{"error":"model 'missing' not found"}"#,
            &mut |_: &str| {},
            &mut on_reasoning,
        );
        assert!(
            error
                .expect_err("error")
                .contains("model 'missing' not found")
        );
    }

    #[tokio::test]
    #[ignore = "requires a local Ollama server (MT_TEST_OLLAMA_MODEL, optional MT_TEST_OLLAMA_URL)"]
    async fn ollama_smoke_from_env() {
        let url =
            std::env::var("MT_TEST_OLLAMA_URL").unwrap_or_else(|_| DEFAULT_BASE_URL.to_owned());
        let model = std::env::var("MT_TEST_OLLAMA_MODEL").expect("MT_TEST_OLLAMA_MODEL");
        let models = list_models(&url, "").await.expect("list models");
        assert!(
            models.iter().any(|item| item.name == model),
            "model {model} not installed"
        );
        let config = crate::ai::model::AiProviderConfig {
            protocol: "ollama".to_owned(),
            base_url: url,
            model: model.clone(),
            timeout_ms: 120_000,
            max_tokens: None,
        };
        let client = crate::ai::provider::ProviderClient::from_config(&config, String::new())
            .expect("client");
        let mut deltas = String::new();
        let mut reasoning = String::new();
        let cancel = crate::ai::runtime::AiCancel::new();
        let reply = client
            .complete(
                &[ChatMessage::user("Reply with the single word: ok")],
                &[],
                &cancel,
                &mut |text| deltas.push_str(text),
                &mut |text| reasoning.push_str(text),
            )
            .await
            .expect("chat");
        assert!(!reply.content.trim().is_empty(), "empty reply");
        println!(
            "ollama smoke ok: model={model} content={:?}",
            reply.content.trim()
        );
    }

    #[test]
    fn parses_model_list() {
        let value = json!({
            "models": [
                {"name":"qwen2.5:7b","size":123,"modified_at":"2026-01-01","details":{"parameter_size":"7.6B","quantization_level":"Q4_K_M"}},
                {"name":"","size":1},
                {"model":"llama3.1:8b","size":456,"modified_at":"2026-01-02"}
            ]
        });
        let models = model_list(&value);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "llama3.1:8b");
        assert_eq!(models[1].parameter_size.as_deref(), Some("7.6B"));
        assert_eq!(models[1].quantization_level.as_deref(), Some("Q4_K_M"));
    }
}
