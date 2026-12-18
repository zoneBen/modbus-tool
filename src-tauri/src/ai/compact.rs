//! Conversation context compaction: summarizes older active messages into a
//! single summary message and keeps the most recent messages intact, similar
//! to `/compact` / auto-compact in mature coding agents.

use super::model::AiMessageDto;
use super::provider::{ChatMessage, ProviderClient};
use super::redact::truncate_text;
use super::runtime::{AiCancel, AiRuntime};

pub const KEEP_RECENT_MESSAGES: usize = 10;
const MAX_TRANSCRIPT_CHARS: usize = 80_000;
const MAX_MESSAGE_CHARS: usize = 4_000;
const SUMMARY_MAX_CHARS: usize = 6000;

const COMPACT_SYSTEM_PROMPT: &str = "你是对话上下文压缩助手。请把提供的早期对话压缩成结构化的中文摘要，用于后续继续完成任务。\n\
要求：\n\
1. 保留用户目标与约束、已确认的事实与数据（主机/IP/路径/任务包/命令/关键工具结果）、当前进度、未完成步骤、重要决定与错误教训。\n\
2. 删除寒暄、重复内容和无关细节；不要编造未出现的信息。\n\
3. 使用简洁的 Markdown 列表，控制在 800-2000 字以内。";

fn previous_is_pending_tool_call(messages: &[AiMessageDto], index: usize) -> bool {
    let previous = &messages[index - 1];
    previous.role == "assistant" && !previous.tool_calls.is_empty()
}

fn is_safe_boundary(messages: &[AiMessageDto], index: usize) -> bool {
    index > 0
        && index < messages.len()
        && !previous_is_pending_tool_call(messages, index)
        && messages[index].role != "tool"
}

/// Choose where to split active messages into `[older | recent]`.
/// Prefers a user message boundary; otherwise falls back to any boundary that
/// does not split an assistant tool_call from its tool results.
pub fn choose_split_index(messages: &[AiMessageDto], keep_recent: usize) -> Option<usize> {
    if messages.len() <= keep_recent + 1 {
        return None;
    }
    let target = messages.len().saturating_sub(keep_recent).max(1);
    if let Some(index) = (1..=target)
        .rev()
        .find(|&index| is_safe_boundary(messages, index) && messages[index].role == "user")
    {
        return Some(index);
    }
    (1..=target)
        .rev()
        .find(|&index| is_safe_boundary(messages, index))
}

fn role_label(message: &AiMessageDto) -> &str {
    match message.role.as_str() {
        "summary" => "历史摘要",
        "user" => "用户",
        "assistant" => "AI 助手",
        "tool" => "工具结果",
        other => other,
    }
}

/// Render older messages into a bounded plain-text transcript for the
/// compaction model call.
pub fn build_transcript(messages: &[AiMessageDto]) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(messages.len());
    for message in messages {
        let mut header = role_label(message).to_owned();
        if let Some(name) = message.name.as_deref().filter(|name| !name.is_empty()) {
            header.push(' ');
            header.push_str(name);
        }
        if !message.tool_calls.is_empty() {
            let names: Vec<&str> = message
                .tool_calls
                .iter()
                .map(|call| call.name.as_str())
                .collect();
            header.push_str(&format!(" [工具调用: {}]", names.join(", ")));
        }
        let body = truncate_text(message.content.trim(), MAX_MESSAGE_CHARS);
        parts.push(format!("### {header}\n{body}\n"));
    }
    let joined = parts.join("\n");
    if joined.chars().count() <= MAX_TRANSCRIPT_CHARS {
        return joined;
    }
    // Keep the most recent part of the older transcript when it is huge.
    let mut tail: Vec<char> = joined.chars().rev().take(MAX_TRANSCRIPT_CHARS).collect();
    tail.reverse();
    format!("[更早内容已省略]\n{}", tail.into_iter().collect::<String>())
}

/// Summarize older active messages and persist the summary. Returns
/// `(summary_message, compacted_count)` or `Ok(None)` when the conversation is
/// still short enough that compaction is unnecessary.
pub async fn compact_messages_with_client(
    runtime: &AiRuntime,
    client: &ProviderClient,
    conversation_id: &str,
    cancel: &AiCancel,
    active_messages: &[AiMessageDto],
) -> Result<Option<(AiMessageDto, u32)>, String> {
    let Some(split) = choose_split_index(active_messages, KEEP_RECENT_MESSAGES) else {
        return Ok(None);
    };
    if split == 0 {
        return Ok(None);
    }
    let older = &active_messages[..split];
    let transcript = build_transcript(older);
    let request = vec![
        ChatMessage::system(COMPACT_SYSTEM_PROMPT),
        ChatMessage::user(format!("以下是需要压缩的早期对话记录：\n\n{transcript}")),
    ];
    let mut on_delta = |_: &str| {};
    let mut on_reasoning = |_: &str| {};
    let response = client
        .complete(&request, &[], cancel, &mut on_delta, &mut on_reasoning)
        .await?;
    let summary = truncate_text(response.content.trim(), SUMMARY_MAX_CHARS);
    if summary.trim().is_empty() {
        return Err("上下文压缩结果为空".to_owned());
    }
    let summary_timestamp = active_messages
        .get(split)
        .map(|message| message.created_at_ms.saturating_sub(1))
        .unwrap_or(0);
    let ids: Vec<String> = older.iter().map(|message| message.id.clone()).collect();
    let message = runtime.store.compact_conversation_messages(
        conversation_id,
        &ids,
        &summary,
        summary_timestamp,
    )?;
    Ok(Some((message, older.len() as u32)))
}

/// Approximate active transcript size used for auto-compaction triggering.
pub fn active_transcript_chars(messages: &[AiMessageDto]) -> usize {
    messages
        .iter()
        .map(|message| {
            message.content.chars().count()
                + message
                    .tool_calls
                    .iter()
                    .map(|call| call.name.chars().count() + call.arguments.chars().count())
                    .sum::<usize>()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(id: &str, role: &str, content: &str, timestamp: i64) -> AiMessageDto {
        AiMessageDto {
            id: id.to_owned(),
            conversation_id: "conv".to_owned(),
            role: role.to_owned(),
            content: content.to_owned(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            name: None,
            attachments: Vec::new(),
            created_at_ms: timestamp,
        }
    }

    #[test]
    fn prefers_user_boundary_and_keeps_recent_messages() {
        let mut messages = Vec::new();
        for index in 0..12 {
            let role = if index % 2 == 0 { "user" } else { "assistant" };
            messages.push(message(&format!("m{index}"), role, "hello", index as i64));
        }
        let split = choose_split_index(&messages, 4).expect("split");
        assert_eq!(messages[split].role, "user");
        assert_eq!(messages.len() - split, 4);
    }

    #[test]
    fn avoids_splitting_tool_call_groups_in_single_turn_runs() {
        let mut messages = vec![message("u1", "user", "update service", 1)];
        for index in 0..12 {
            messages.push(message(
                &format!("a{index}"),
                "assistant",
                "",
                10 + index * 2,
            ));
            messages.last_mut().expect("assistant").tool_calls =
                vec![super::super::model::AiToolCallRecord {
                    id: format!("call{index}"),
                    name: "ssh_execute".to_owned(),
                    arguments: json!({"command":"id"}).to_string(),
                }];
            messages.push(message(
                &format!("t{index}"),
                "tool",
                "{\"stdout\":\"ok\"}",
                11 + index * 2,
            ));
        }
        let split = choose_split_index(&messages, 4).expect("split");
        assert!(split > 0);
        assert_ne!(messages[split].role, "tool");
        assert!(
            !(messages[split - 1].role == "assistant"
                && !messages[split - 1].tool_calls.is_empty())
        );
    }

    #[test]
    fn skips_compaction_for_short_conversations() {
        let messages = vec![
            message("u1", "user", "hi", 1),
            message("a1", "assistant", "hello", 2),
        ];
        assert!(choose_split_index(&messages, 10).is_none());
    }

    #[test]
    fn builds_compact_transcript_with_labels_and_tool_names() {
        let mut assistant = message("a1", "assistant", "检查中", 2);
        assistant.tool_calls = vec![super::super::model::AiToolCallRecord {
            id: "c1".to_owned(),
            name: "ssh_execute".to_owned(),
            arguments: "{}".to_owned(),
        }];
        let mut tool = message("t1", "tool", "ok", 3);
        tool.name = Some("ssh_execute".to_owned());
        let transcript = build_transcript(&[
            message("u1", "user", "问题描述", 1),
            assistant,
            tool,
            message("s1", "summary", "旧摘要", 4),
        ]);
        assert!(transcript.contains("### 用户"));
        assert!(transcript.contains("### AI 助手 [工具调用: ssh_execute]"));
        assert!(transcript.contains("### 工具结果 ssh_execute"));
        assert!(transcript.contains("### 历史摘要"));
    }

    #[test]
    fn counts_active_transcript_chars_including_tool_arguments() {
        let mut assistant = message("a1", "assistant", "abc", 1);
        assistant.tool_calls = vec![super::super::model::AiToolCallRecord {
            id: "c1".to_owned(),
            name: "ssh".to_owned(),
            arguments: "{\"x\":1}".to_owned(),
        }];
        assert_eq!(active_transcript_chars(&[assistant]), 3 + 3 + 7);
    }
}
