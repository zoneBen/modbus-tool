//! OpenAI-compatible chat-completions client with SSE streaming and tool calls.

use std::collections::BTreeMap;
use std::time::Duration;

use futures::StreamExt;
use reqwest::header::CONTENT_TYPE;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::anthropic;
use super::model::AiProviderConfig;
use super::ollama;
use super::redact::safe_text;
use super::runtime::AiCancel;

/// Sentinel error returned when a run is cancelled by the user.
pub const CANCELLED: &str = "__ai_cancelled__";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChatToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChatImage {
    pub media_type: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub tool_calls: Vec<ChatToolCall>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    /// Upstream finish/stop reason (diagnostics only, never sent back to API).
    #[serde(default, skip_serializing)]
    pub finish_reason: Option<String>,
    /// Character count of optional reasoning/thinking deltas (diagnostics only).
    #[serde(default, skip_serializing)]
    pub reasoning_chars: usize,
    /// Inline images attached to a user message (vision input).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ChatImage>,
}

impl ChatMessage {
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_owned(),
            content: content.into(),
            ..Self::default()
        }
    }

    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_owned(),
            content: content.into(),
            ..Self::default()
        }
    }

    pub fn user_with_images(content: impl Into<String>, images: Vec<ChatImage>) -> Self {
        Self {
            role: "user".to_owned(),
            content: content.into(),
            images,
            ..Self::default()
        }
    }

    pub fn tool(
        tool_call_id: impl Into<String>,
        name: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            role: "tool".to_owned(),
            content: content.into(),
            tool_call_id: Some(tool_call_id.into()),
            name: Some(name.into()),
            ..Self::default()
        }
    }
}

/// Build the API JSON representation of a message.
pub fn to_api_message(message: &ChatMessage) -> Value {
    match message.role.as_str() {
        "assistant" if !message.tool_calls.is_empty() => {
            let content = if message.content.is_empty() {
                Value::Null
            } else {
                Value::String(message.content.clone())
            };
            let tool_calls: Vec<Value> = message
                .tool_calls
                .iter()
                .map(|call| {
                    json!({
                        "id": call.id,
                        "type": "function",
                        "function": { "name": call.name, "arguments": call.arguments }
                    })
                })
                .collect();
            json!({
                "role": "assistant",
                "content": content,
                "tool_calls": tool_calls
            })
        }
        "tool" => json!({
            "role": "tool",
            "tool_call_id": message.tool_call_id.clone().unwrap_or_default(),
            "content": message.content
        }),
        "user" if !message.images.is_empty() => {
            let mut parts: Vec<Value> = Vec::new();
            if !message.content.is_empty() {
                parts.push(json!({ "type": "text", "text": message.content }));
            }
            for image in &message.images {
                parts.push(json!({
                    "type": "image_url",
                    "image_url": {
                        "url": format!("data:{};base64,{}", image.media_type, image.data_base64)
                    }
                }));
            }
            json!({ "role": "user", "content": parts })
        }
        other => json!({
            "role": other,
            "content": message.content
        }),
    }
}

/// Normalize a provider Base URL into a chat-completions endpoint.
pub fn normalize_endpoint(base_url: &str) -> Result<String, String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("未配置 LLM Base URL（设置 → AI 助手）".to_owned());
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("LLM Base URL 必须以 http:// 或 https:// 开头".to_owned());
    }
    if trimmed.ends_with("/chat/completions") {
        return Ok(trimmed.to_owned());
    }
    let after_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    if after_scheme.contains('/') {
        Ok(format!("{trimmed}/chat/completions"))
    } else {
        Ok(format!("{trimmed}/v1/chat/completions"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderProtocol {
    OpenAi,
    Anthropic,
    Ollama,
}

pub struct ProviderClient {
    pub protocol: ProviderProtocol,
    pub endpoint: String,
    pub api_key: String,
    pub model: String,
    pub timeout_ms: u64,
    pub max_tokens: Option<u32>,
    /// Stable per-conversation identifier sent as `x-opencode-session` so
    /// OpenCode Go compatible gateways can route and cache prompts efficiently.
    pub session_id: String,
}

impl ProviderClient {
    pub fn from_config(config: &AiProviderConfig, api_key: String) -> Result<Self, String> {
        let protocol = if config.protocol.trim().eq_ignore_ascii_case("anthropic") {
            ProviderProtocol::Anthropic
        } else if config.protocol.trim().eq_ignore_ascii_case("ollama") {
            ProviderProtocol::Ollama
        } else {
            ProviderProtocol::OpenAi
        };
        let endpoint = match protocol {
            ProviderProtocol::OpenAi => normalize_endpoint(&config.base_url)?,
            ProviderProtocol::Anthropic => anthropic::normalize_endpoint(&config.base_url)?,
            ProviderProtocol::Ollama => ollama::normalize_endpoint(&config.base_url)?,
        };
        if config.model.trim().is_empty() {
            return Err("未配置 LLM 模型名称（设置 → AI 助手）".to_owned());
        }
        Ok(Self {
            protocol,
            endpoint,
            api_key,
            model: config.model.trim().to_owned(),
            timeout_ms: config.timeout_ms,
            max_tokens: config.max_tokens,
            session_id: Uuid::new_v4().to_string(),
        })
    }

    pub fn with_session_id(mut self, session_id: impl Into<String>) -> Self {
        let session_id = session_id.into();
        if !session_id.trim().is_empty() {
            self.session_id = session_id.trim().to_owned();
        }
        self
    }

    fn session_header_value(&self) -> String {
        let cleaned: String = self
            .session_id
            .chars()
            .filter(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | ':')
            })
            .take(128)
            .collect();
        if cleaned.is_empty() {
            Uuid::new_v4().to_string()
        } else {
            cleaned
        }
    }

    fn user_agent(&self) -> String {
        format!("modbus-tool/{}", env!("CARGO_PKG_VERSION"))
    }

    pub fn protocol_label(&self) -> &'static str {
        match self.protocol {
            ProviderProtocol::OpenAi => "openai",
            ProviderProtocol::Anthropic => "anthropic",
            ProviderProtocol::Ollama => "ollama",
        }
    }

    fn request_body(&self, messages: &[ChatMessage], tools: &[Value]) -> Value {
        let api_messages: Vec<Value> = messages.iter().map(to_api_message).collect();
        let mut body = json!({
            "model": self.model,
            "messages": api_messages,
            "stream": true
        });
        if !tools.is_empty() {
            body["tools"] = Value::Array(tools.to_vec());
            body["tool_choice"] = json!("auto");
        }
        if let Some(max_tokens) = self.max_tokens.filter(|value| *value > 0) {
            body["max_tokens"] = json!(max_tokens);
        }
        body
    }

    /// Perform one chat-completion turn. Text deltas are forwarded through
    /// `on_delta`; the accumulated assistant message is returned.
    pub async fn complete(
        &self,
        messages: &[ChatMessage],
        tools: &[Value],
        cancel: &AiCancel,
        on_delta: &mut (dyn FnMut(&str) + Send),
        on_reasoning: &mut (dyn FnMut(&str) + Send),
    ) -> Result<ChatMessage, String> {
        if cancel.is_cancelled() {
            return Err(CANCELLED.to_owned());
        }
        let timeout = Duration::from_millis(self.timeout_ms.clamp(10_000, 600_000));
        match self.protocol {
            ProviderProtocol::OpenAi => {
                let completed = match tokio::time::timeout(
                    timeout,
                    self.send_openai(messages, tools, cancel, on_delta, on_reasoning),
                )
                .await
                {
                    Ok(result) => result?,
                    Err(_) => return Err(self.timeout_error()),
                };
                if completed.content.trim().is_empty() && completed.tool_calls.is_empty() {
                    return Err(empty_response_error(self.protocol, &completed));
                }
                Ok(completed)
            }
            ProviderProtocol::Anthropic => {
                let configured = self.max_tokens;
                let mut budget = configured.unwrap_or(anthropic::DEFAULT_MAX_TOKENS);
                loop {
                    let completed = match tokio::time::timeout(
                        timeout,
                        self.send_anthropic(
                            messages,
                            tools,
                            cancel,
                            on_delta,
                            on_reasoning,
                            budget,
                        ),
                    )
                    .await
                    {
                        Ok(result) => result?,
                        Err(_) => return Err(self.timeout_error()),
                    };
                    if !(completed.content.trim().is_empty() && completed.tool_calls.is_empty()) {
                        return Ok(completed);
                    }
                    let finish = completed.finish_reason.as_deref().unwrap_or_default();
                    let truncated = matches!(finish, "max_tokens" | "length");
                    // When maxTokens is left empty (auto mode), raise the output
                    // budget once so reasoning-heavy models can finish their reply.
                    if configured.is_none() && truncated && budget < anthropic::MAX_AUTO_MAX_TOKENS
                    {
                        budget = anthropic::MAX_AUTO_MAX_TOKENS.min(budget.saturating_mul(2));
                        continue;
                    }
                    let mut message = empty_response_error(self.protocol, &completed);
                    if configured.is_none() {
                        message.push_str(&format!("（已自动尝试 max_tokens={budget}）"));
                    }
                    return Err(message);
                }
            }
            ProviderProtocol::Ollama => {
                let completed = match tokio::time::timeout(
                    timeout,
                    self.send_ollama(messages, tools, cancel, on_delta, on_reasoning),
                )
                .await
                {
                    Ok(result) => result?,
                    Err(_) => return Err(self.timeout_error()),
                };
                if completed.content.trim().is_empty() && completed.tool_calls.is_empty() {
                    return Err(empty_response_error(self.protocol, &completed));
                }
                Ok(completed)
            }
        }
    }

    fn timeout_error(&self) -> String {
        format!(
            "LLM 请求超时（{} ms），可在设置中调大超时时间（协议 {}，模型 {}）",
            self.timeout_ms,
            self.protocol_label(),
            self.model
        )
    }

    async fn send_openai(
        &self,
        messages: &[ChatMessage],
        tools: &[Value],
        cancel: &AiCancel,
        on_delta: &mut (dyn FnMut(&str) + Send),
        on_reasoning: &mut (dyn FnMut(&str) + Send),
    ) -> Result<ChatMessage, String> {
        let body = self.request_body(messages, tools);
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|error| format!("创建 LLM HTTP 客户端失败: {error}"))?;
        let response = self.send_http(&client, &body, &[], cancel).await?;
        let status = response.status();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_lowercase();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(format!(
                "LLM 返回 HTTP {}: {}",
                status.as_u16(),
                safe_text(text.trim(), 800)
            ));
        }
        if content_type.contains("text/event-stream") {
            let mut stream = response.bytes_stream();
            // Keep raw bytes until a full line arrives so multi-byte UTF-8
            // characters split across network chunks are not corrupted.
            let mut buffer: Vec<u8> = Vec::new();
            let mut accumulator = StreamAccumulator::default();
            'stream: loop {
                let next = tokio::select! {
                    _ = cancel.cancelled() => return Err(CANCELLED.to_owned()),
                    chunk = stream.next() => chunk,
                };
                let Some(chunk) = next else {
                    break;
                };
                let chunk = chunk.map_err(|error| {
                    format!("读取 LLM 流失败: {}", describe_error_chain(&error))
                })?;
                buffer.extend_from_slice(&chunk);
                while let Some(index) = buffer.iter().position(|byte| *byte == b'\n') {
                    let raw_line: Vec<u8> = buffer.drain(..=index).collect();
                    let line = String::from_utf8_lossy(&raw_line);
                    let line = line.trim_end_matches(['\r', '\n']);
                    if process_sse_line(line, &mut accumulator, on_delta, on_reasoning)? {
                        break 'stream;
                    }
                }
            }
            if !buffer.is_empty() {
                let line = String::from_utf8_lossy(&buffer);
                let _ = process_sse_line(
                    line.trim_end_matches(['\r', '\n']),
                    &mut accumulator,
                    on_delta,
                    on_reasoning,
                )?;
            }
            Ok(accumulator.finish())
        } else {
            let text = response
                .text()
                .await
                .map_err(|error| format!("读取 LLM 响应失败: {}", describe_error_chain(&error)))?;
            parse_completion_text(&text, on_reasoning)
        }
    }

    async fn send_anthropic(
        &self,
        messages: &[ChatMessage],
        tools: &[Value],
        cancel: &AiCancel,
        on_delta: &mut (dyn FnMut(&str) + Send),
        on_reasoning: &mut (dyn FnMut(&str) + Send),
        max_tokens: u32,
    ) -> Result<ChatMessage, String> {
        let body = anthropic::build_request_body(&self.model, max_tokens, messages, tools);
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|error| format!("创建 LLM HTTP 客户端失败: {error}"))?;
        let headers = [
            ("anthropic-version", anthropic::ANTHROPIC_VERSION.to_owned()),
            ("x-opencode-session", self.session_header_value()),
        ];
        let response = self.send_http(&client, &body, &headers, cancel).await?;
        let status = response.status();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_lowercase();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(format!(
                "LLM 返回 HTTP {}: {}",
                status.as_u16(),
                safe_text(text.trim(), 800)
            ));
        }
        let mut forward = |text: &str| on_delta(text);
        let mut forward_reasoning = |text: &str| on_reasoning(text);
        if content_type.contains("text/event-stream") {
            let mut stream = response.bytes_stream();
            let mut buffer: Vec<u8> = Vec::new();
            let mut accumulator = anthropic::StreamAccumulator::default();
            'stream: loop {
                let next = tokio::select! {
                    _ = cancel.cancelled() => return Err(CANCELLED.to_owned()),
                    chunk = stream.next() => chunk,
                };
                let Some(chunk) = next else {
                    break;
                };
                let chunk = chunk.map_err(|error| {
                    format!("读取 LLM 流失败: {}", describe_error_chain(&error))
                })?;
                buffer.extend_from_slice(&chunk);
                while let Some(index) = buffer.iter().position(|byte| *byte == b'\n') {
                    let raw_line: Vec<u8> = buffer.drain(..=index).collect();
                    let line = String::from_utf8_lossy(&raw_line);
                    let line = line.trim_end_matches(['\r', '\n']);
                    if anthropic::process_sse_line(
                        line,
                        &mut accumulator,
                        &mut forward,
                        &mut forward_reasoning,
                    )? {
                        break 'stream;
                    }
                }
            }
            if !buffer.is_empty() {
                let line = String::from_utf8_lossy(&buffer);
                let _ = anthropic::process_sse_line(
                    line.trim_end_matches(['\r', '\n']),
                    &mut accumulator,
                    &mut forward,
                    &mut forward_reasoning,
                )?;
            }
            Ok(accumulator.finish())
        } else {
            let text = response
                .text()
                .await
                .map_err(|error| format!("读取 LLM 响应失败: {}", describe_error_chain(&error)))?;
            anthropic::parse_non_stream(&text, &mut forward, &mut forward_reasoning)
        }
    }

    async fn send_ollama(
        &self,
        messages: &[ChatMessage],
        tools: &[Value],
        cancel: &AiCancel,
        on_delta: &mut (dyn FnMut(&str) + Send),
        on_reasoning: &mut (dyn FnMut(&str) + Send),
    ) -> Result<ChatMessage, String> {
        let body = ollama::build_request_body(&self.model, messages, tools, self.max_tokens);
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|error| format!("创建 LLM HTTP 客户端失败: {error}"))?;
        let response = self.send_http(&client, &body, &[], cancel).await?;
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(ollama::status_error(&text, status.as_u16()));
        }
        let mut forward = |text: &str| on_delta(text);
        let mut forward_reasoning = |text: &str| on_reasoning(text);
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_lowercase();
        if content_type.contains("application/json") {
            let text = response
                .text()
                .await
                .map_err(|error| format!("读取 LLM 响应失败: {}", describe_error_chain(&error)))?;
            return ollama::parse_non_stream(&text, &mut forward, &mut forward_reasoning);
        }
        let mut stream = response.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        let mut accumulator = ollama::StreamAccumulator::default();
        'stream: loop {
            let next = tokio::select! {
                _ = cancel.cancelled() => return Err(CANCELLED.to_owned()),
                chunk = stream.next() => chunk,
            };
            let Some(chunk) = next else {
                break;
            };
            let chunk = chunk
                .map_err(|error| format!("读取 LLM 流失败: {}", describe_error_chain(&error)))?;
            buffer.extend_from_slice(&chunk);
            while let Some(index) = buffer.iter().position(|byte| *byte == b'\n') {
                let raw_line: Vec<u8> = buffer.drain(..=index).collect();
                let line = String::from_utf8_lossy(&raw_line);
                if ollama::process_stream_line(
                    line.trim_end_matches(['\r', '\n']),
                    &mut accumulator,
                    &mut forward,
                    &mut forward_reasoning,
                )? {
                    break 'stream;
                }
            }
        }
        if !buffer.is_empty() {
            let line = String::from_utf8_lossy(&buffer);
            let _ = ollama::process_stream_line(
                line.trim_end_matches(['\r', '\n']),
                &mut accumulator,
                &mut forward,
                &mut forward_reasoning,
            )?;
        }
        Ok(accumulator.finish())
    }

    async fn send_http(
        &self,
        client: &reqwest::Client,
        body: &Value,
        extra_headers: &[(&str, String)],
        cancel: &AiCancel,
    ) -> Result<reqwest::Response, String> {
        let key = self.api_key.trim();
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            let mut request = client
                .post(&self.endpoint)
                .header(CONTENT_TYPE, "application/json")
                .header(reqwest::header::USER_AGENT, self.user_agent())
                .json(body);
            for (name, value) in extra_headers {
                request = request.header(*name, value.as_str());
            }
            if !key.is_empty() {
                if self.protocol == ProviderProtocol::Anthropic {
                    request = request.header("x-api-key", key);
                }
                request = request.bearer_auth(key);
            }
            match request.send().await {
                Ok(response) => return Ok(response),
                Err(error) => {
                    let retryable = !error.is_builder();
                    if retryable && attempt < 3 && !cancel.is_cancelled() {
                        let delay = Duration::from_millis(700 * 2u64.pow(attempt - 1));
                        tokio::select! {
                            _ = cancel.cancelled() => return Err(CANCELLED.to_owned()),
                            _ = tokio::time::sleep(delay) => {}
                        }
                        continue;
                    }
                    return Err(self.describe_request_error(&error));
                }
            }
        }
    }

    fn describe_request_error(&self, error: &reqwest::Error) -> String {
        let mut tags: Vec<&str> = Vec::new();
        if error.is_timeout() {
            tags.push("timeout");
        }
        if error.is_connect() {
            tags.push("connect");
        }
        if error.is_body() {
            tags.push("body");
        }
        if error.is_decode() {
            tags.push("decode");
        }
        let tag_text = if tags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", tags.join(", "))
        };
        format!(
            "请求 LLM 失败（协议 {}，端点 {}，模型 {}）{}: {}。请检查网络连接、代理/DNS 或服务端是否可访问",
            self.protocol_label(),
            self.endpoint,
            self.model,
            tag_text,
            describe_error_chain(error)
        )
    }
}

fn describe_error_chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut parts: Vec<String> = vec![error.to_string()];
    let mut source = error.source();
    while let Some(cause) = source {
        let text = cause.to_string();
        if !text.is_empty() && !parts.iter().any(|existing| existing == &text) {
            parts.push(text);
        }
        source = cause.source();
    }
    parts.join(" -> ")
}

/// Returns `Ok(true)` when the `[DONE]` sentinel was received.
fn process_sse_line(
    raw_line: &str,
    accumulator: &mut StreamAccumulator,
    on_delta: &mut (dyn FnMut(&str) + Send),
    on_reasoning: &mut (dyn FnMut(&str) + Send),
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
        // Ignore non-JSON keepalive payloads.
        return Ok(false);
    };
    if let Some(error) = value.get("error") {
        return Err(format!(
            "LLM 流返回错误: {}",
            safe_text(&error.to_string(), 600)
        ));
    }
    accumulator.apply(&value, on_delta, on_reasoning);
    Ok(false)
}

#[derive(Default)]
struct ToolCallAccum {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
pub struct StreamAccumulator {
    content: String,
    tool_calls: BTreeMap<usize, ToolCallAccum>,
    finish_reason: Option<String>,
    reasoning_chars: usize,
}

fn content_to_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

impl StreamAccumulator {
    pub fn apply(
        &mut self,
        value: &Value,
        on_delta: &mut (dyn FnMut(&str) + Send),
        on_reasoning: &mut (dyn FnMut(&str) + Send),
    ) {
        let Some(choice) = value
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
        else {
            return;
        };
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str)
            && !reason.is_empty()
        {
            self.finish_reason = Some(reason.to_owned());
        }
        let payload = choice.get("delta").or_else(|| choice.get("message"));
        let Some(payload) = payload else {
            return;
        };
        for key in ["reasoning_content", "reasoning", "thinking"] {
            if let Some(value) = payload.get(key) {
                let text = content_to_string(value);
                if !text.is_empty() {
                    self.reasoning_chars += text.chars().count();
                    on_reasoning(&text);
                }
            }
        }
        if let Some(content) = payload.get("content")
            && !content.is_null()
        {
            let text = content_to_string(content);
            if !text.is_empty() {
                self.content.push_str(&text);
                on_delta(&text);
            }
        }
        if let Some(calls) = payload.get("tool_calls").and_then(Value::as_array) {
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
                    if let Some(name) = function.get("name").and_then(Value::as_str)
                        && !name.is_empty()
                    {
                        entry.name = name.to_owned();
                    }
                    if let Some(arguments) = function.get("arguments").and_then(Value::as_str) {
                        entry.arguments.push_str(arguments);
                    }
                }
            }
        }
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

fn parse_completion_text(
    text: &str,
    on_reasoning: &mut (dyn FnMut(&str) + Send),
) -> Result<ChatMessage, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| {
        format!(
            "LLM 响应不是有效 JSON: {error} | {}",
            safe_text(text.trim(), 400)
        )
    })?;
    if let Some(error) = value.get("error") {
        return Err(format!(
            "LLM 返回错误: {}",
            safe_text(&error.to_string(), 600)
        ));
    }
    let choice = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .ok_or_else(|| "LLM 响应缺少 choices[0].message".to_owned())?;
    let finish_reason = choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .filter(|reason| !reason.is_empty())
        .map(str::to_owned);
    let message = choice
        .get("message")
        .ok_or_else(|| "LLM 响应缺少 choices[0].message".to_owned())?;
    let mut reasoning_chars = 0usize;
    for key in ["reasoning_content", "reasoning", "thinking"] {
        if let Some(value) = message.get(key) {
            let text = content_to_string(value);
            if !text.is_empty() {
                reasoning_chars += text.chars().count();
                on_reasoning(&text);
            }
        }
    }
    let content = message
        .get("content")
        .map(|value| {
            if value.is_null() {
                String::new()
            } else {
                content_to_string(value)
            }
        })
        .unwrap_or_default();
    let tool_calls = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .map(|calls| {
            calls
                .iter()
                .filter_map(|call| {
                    let function = call.get("function")?;
                    let name = function.get("name")?.as_str()?.to_owned();
                    let arguments = match function.get("arguments") {
                        Some(Value::String(text)) => text.clone(),
                        Some(other) if !other.is_null() => other.to_string(),
                        _ => "{}".to_owned(),
                    };
                    let id = call
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("call_{}", Uuid::new_v4().simple()));
                    Some(ChatToolCall {
                        id,
                        name,
                        arguments,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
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

/// Build an actionable error message when a provider returns neither text nor
/// tool calls. Captures finish/stop reason and reasoning length so the UI and
/// diagnostics panel can explain the real cause instead of a generic failure.
pub fn empty_response_error(protocol: ProviderProtocol, message: &ChatMessage) -> String {
    let finish = message.finish_reason.as_deref().unwrap_or("unknown");
    let reasoning = message.reasoning_chars;
    let content_chars = message.content.chars().count();
    let hint = match finish {
        "max_tokens" | "length" => {
            "输出达到最大 Token 上限，可能被思考/推理内容耗尽或回复过长；请在 设置 → AI 助手 增大「最大输出 Token」或更换模型"
        }
        "content_filter" => "响应被上游内容安全策略过滤",
        "refusal" => "模型拒绝回答（refusal）",
        "stop" | "end_turn" => {
            if reasoning > 0 {
                "模型只返回了思考/推理内容，没有正文或工具调用（上游可能返回了 reasoning/thinking 字段而正文为空）；请尝试增大最大输出 Token、更换模型或关闭思考模式"
            } else {
                "模型正常结束但正文和工具调用均为空，可能是上游网关/代理异常或上下文过长"
            }
        }
        "tool_use" | "tool_calls" => {
            "模型声明了工具调用但未返回有效 tool_calls（上游代理格式异常）"
        }
        _ => "模型返回空响应（无正文且无工具调用），可能是上游网关/代理异常、上下文过长或内容过滤",
    };
    let protocol_label = match protocol {
        ProviderProtocol::OpenAi => "openai",
        ProviderProtocol::Anthropic => "anthropic",
        ProviderProtocol::Ollama => "ollama",
    };
    format!(
        "模型未返回任何内容：{hint}。详情：protocol={protocol_label} finish_reason={finish} content_chars={content_chars} reasoning_chars={reasoning}。已记录到「AI 助手 → 排查日志」。"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_response_error_explains_finish_reason_and_reasoning() {
        let message = ChatMessage {
            role: "assistant".to_owned(),
            content: String::new(),
            finish_reason: Some("max_tokens".to_owned()),
            reasoning_chars: 1234,
            ..Default::default()
        };
        let error = empty_response_error(ProviderProtocol::Anthropic, &message);
        assert!(error.contains("最大 Token 上限"));
        assert!(error.contains("finish_reason=max_tokens"));
        assert!(error.contains("reasoning_chars=1234"));
        assert!(error.contains("protocol=anthropic"));
        let only_reasoning = ChatMessage {
            finish_reason: Some("end_turn".to_owned()),
            reasoning_chars: 42,
            ..Default::default()
        };
        let error = empty_response_error(ProviderProtocol::OpenAi, &only_reasoning);
        assert!(error.contains("只返回了思考/推理内容"));
    }

    #[tokio::test]
    async fn performs_ollama_native_streaming_tool_call() {
        use std::sync::{Arc, Mutex};

        use axum::Json;
        use axum::extract::State;
        use axum::response::IntoResponse;
        use axum::routing::post;

        #[derive(Clone)]
        struct Captured(Arc<Mutex<Option<Value>>>);

        async fn handler(
            State(captured): State<Captured>,
            Json(body): Json<Value>,
        ) -> impl IntoResponse {
            *captured
                .0
                .lock()
                .unwrap_or_else(|poison| poison.into_inner()) = Some(body);
            let ndjson = concat!(
                "{\"message\":{\"role\":\"assistant\",\"content\":\"\",\"thinking\":\"分析\"},\"done\":false}\n",
                "{\"message\":{\"role\":\"assistant\",\"content\":\"调用工具\"},\"done\":false}\n",
                "{\"message\":{\"role\":\"assistant\",\"content\":\"\",\"tool_calls\":[{\"id\":\"call_abc\",\"function\":{\"index\":0,\"name\":\"ssh_list\",\"arguments\":{\"x\":1}}}]},\"done\":false}\n",
                "{\"message\":{\"role\":\"assistant\",\"content\":\"\"},\"done\":true,\"done_reason\":\"stop\"}\n"
            );
            (
                [(axum::http::header::CONTENT_TYPE, "application/x-ndjson")],
                ndjson,
            )
        }

        let captured = Captured(Arc::new(Mutex::new(None)));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let app = axum::Router::new()
            .route("/api/chat", post(handler))
            .with_state(captured.clone());
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });

        let config = AiProviderConfig {
            protocol: "ollama".to_owned(),
            base_url: format!("http://127.0.0.1:{port}"),
            model: "qwen3.5:4b".to_owned(),
            timeout_ms: 30_000,
            max_tokens: Some(512),
        };
        let client = ProviderClient::from_config(&config, String::new()).expect("client");
        let cancel = AiCancel::new();
        let mut deltas = String::new();
        let mut reasoning = String::new();
        let reply = client
            .complete(
                &[ChatMessage::user("hi")],
                &[json!({
                    "type": "function",
                    "function": { "name": "ssh_list", "description": "", "parameters": { "type": "object", "properties": {} } }
                })],
                &cancel,
                &mut |text| deltas.push_str(text),
                &mut |text| reasoning.push_str(text),
            )
            .await
            .expect("complete");
        assert_eq!(deltas, "调用工具");
        assert_eq!(reasoning, "分析");
        assert_eq!(reply.content, "调用工具");
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].id, "call_abc");
        assert_eq!(reply.tool_calls[0].name, "ssh_list");
        assert_eq!(reply.tool_calls[0].arguments, "{\"x\":1}");
        let body = captured
            .0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
            .expect("body");
        assert_eq!(body["model"], "qwen3.5:4b");
        assert_eq!(body["stream"], true);
        assert_eq!(body["options"]["num_predict"], 512);
        assert_eq!(body["tools"][0]["function"]["name"], "ssh_list");
        server.abort();
    }

    #[test]
    fn selects_protocol_and_normalizes_ollama_endpoint() {
        let config = AiProviderConfig {
            protocol: "ollama".to_owned(),
            base_url: "http://127.0.0.1:11434".to_owned(),
            model: "qwen2.5:7b".to_owned(),
            timeout_ms: 120_000,
            max_tokens: None,
        };
        let client = ProviderClient::from_config(&config, String::new()).expect("ollama");
        assert_eq!(client.protocol, ProviderProtocol::Ollama);
        assert_eq!(client.protocol_label(), "ollama");
        assert_eq!(client.endpoint, "http://127.0.0.1:11434/api/chat");
        assert_eq!(client.protocol_label(), "ollama");
    }

    #[test]
    fn normalizes_provider_endpoints() {
        assert_eq!(
            normalize_endpoint("https://api.deepseek.com").expect("host"),
            "https://api.deepseek.com/v1/chat/completions"
        );
        assert_eq!(
            normalize_endpoint("https://dashscope.aliyuncs.com/compatible-mode/v1/").expect("qwen"),
            "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions"
        );
        assert_eq!(
            normalize_endpoint("http://localhost:11434/v1/chat/completions").expect("ollama"),
            "http://localhost:11434/v1/chat/completions"
        );
        assert!(normalize_endpoint("").is_err());
        assert!(normalize_endpoint("api.deepseek.com").is_err());
    }

    #[test]
    fn accumulates_streamed_text_and_tool_calls() {
        let mut accumulator = StreamAccumulator::default();
        let mut deltas = String::new();
        let mut on_delta = |text: &str| deltas.push_str(text);
        let chunks = [
            json!({"choices":[{"delta":{"content":"正在"}}]}),
            json!({"choices":[{"delta":{"content":"检查"}}]}),
            json!({"choices":[{"delta":{"tool_calls":[
                {"index":0,"id":"call_1","function":{"name":"ssh_targets","arguments":""}}
            ]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[
                {"index":0,"function":{"arguments":"{\"filter\":\"展厅\"}"}}
            ]}}]}),
        ];
        for chunk in &chunks {
            let mut on_reasoning = |_: &str| {};
            accumulator.apply(chunk, &mut on_delta, &mut on_reasoning);
        }
        let message = accumulator.finish();
        assert_eq!(deltas, "正在检查");
        assert_eq!(message.content, "正在检查");
        assert_eq!(message.tool_calls.len(), 1);
        assert_eq!(message.tool_calls[0].id, "call_1");
        assert_eq!(message.tool_calls[0].name, "ssh_targets");
        assert_eq!(message.tool_calls[0].arguments, "{\"filter\":\"展厅\"}");
    }

    #[test]
    fn parses_non_stream_completion() {
        let body = r#"{
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call_x",
                        "type": "function",
                        "function": {"name": "workspace_snapshot", "arguments": "{}"}
                    }]
                }
            }]
        }"#;
        let mut on_reasoning = |_: &str| {};
        let message = parse_completion_text(body, &mut on_reasoning).expect("parse");
        assert!(message.content.is_empty());
        assert_eq!(message.tool_calls[0].name, "workspace_snapshot");
        let error = parse_completion_text(r#"{"error":{"message":"bad key"}}"#, &mut on_reasoning);
        assert!(error.is_err());
    }

    #[test]
    fn converts_tool_messages_for_api() {
        let message = ChatMessage::tool("call_1", "ssh_read", "{\"ok\":true}");
        let api = to_api_message(&message);
        assert_eq!(api["role"], "tool");
        assert_eq!(api["tool_call_id"], "call_1");
        assert_eq!(api["content"], "{\"ok\":true}");
    }

    #[test]
    fn converts_user_images_for_openai_api() {
        let message = ChatMessage::user_with_images(
            "看看这张截图",
            vec![ChatImage {
                media_type: "image/png".to_owned(),
                data_base64: "iVBORw==".to_owned(),
            }],
        );
        let api = to_api_message(&message);
        assert_eq!(api["role"], "user");
        let parts = api["content"].as_array().expect("parts");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(parts[1]["type"], "image_url");
        assert_eq!(
            parts[1]["image_url"]["url"],
            "data:image/png;base64,iVBORw=="
        );

        let image_only = ChatMessage::user_with_images(
            "",
            vec![ChatImage {
                media_type: "image/jpeg".to_owned(),
                data_base64: "AAAA".to_owned(),
            }],
        );
        let parts = to_api_message(&image_only)["content"]
            .as_array()
            .cloned()
            .expect("image-only parts");
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0]["type"], "image_url");
    }
}
