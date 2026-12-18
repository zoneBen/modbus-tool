//! SQLite persistence for AI conversations, tool audit records and reports.

use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use uuid::Uuid;

use super::model::{
    AiAttachment, AiAuditInsert, AiAuditRecord, AiConversationDetail, AiConversationSummary,
    AiDiagnosticRecord, AiMessageDto, AiReportDetail, AiReportInput, AiReportSummary,
    AiToolCallRecord,
};

const DB_FILE: &str = "ai.db";

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

pub struct AiStore {
    connection: Mutex<Connection>,
}

impl AiStore {
    pub fn open(dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(dir).map_err(|error| format!("创建 AI 数据目录失败: {error}"))?;
        let db_path = dir.join(DB_FILE);
        let connection =
            Connection::open(&db_path).map_err(|error| format!("打开 AI 数据库失败: {error}"))?;
        connection
            .execute_batch(
                r#"
                PRAGMA journal_mode = WAL;
                PRAGMA busy_timeout = 5000;
                CREATE TABLE IF NOT EXISTS ai_conversations (
                    id TEXT PRIMARY KEY,
                    title TEXT NOT NULL DEFAULT '',
                    created_at_ms INTEGER NOT NULL,
                    updated_at_ms INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS ai_messages (
                    id TEXT PRIMARY KEY,
                    conversation_id TEXT NOT NULL,
                    role TEXT NOT NULL,
                    content TEXT NOT NULL DEFAULT '',
                    tool_calls_json TEXT,
                    tool_call_id TEXT,
                    name TEXT,
                    active INTEGER NOT NULL DEFAULT 1,
                    attachments_json TEXT NOT NULL DEFAULT '[]',
                    created_at_ms INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_ai_messages_conv
                    ON ai_messages(conversation_id, created_at_ms);
                CREATE TABLE IF NOT EXISTS ai_audit (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    run_id TEXT NOT NULL DEFAULT '',
                    conversation_id TEXT NOT NULL DEFAULT '',
                    call_id TEXT NOT NULL DEFAULT '',
                    tool_name TEXT NOT NULL,
                    feature TEXT NOT NULL DEFAULT '',
                    risk TEXT NOT NULL DEFAULT '',
                    sensitive INTEGER NOT NULL DEFAULT 0,
                    arguments_json TEXT NOT NULL DEFAULT '{}',
                    result TEXT NOT NULL DEFAULT '',
                    status TEXT NOT NULL DEFAULT '',
                    approved INTEGER,
                    caller TEXT NOT NULL DEFAULT 'assistant',
                    elapsed_ms INTEGER NOT NULL DEFAULT 0,
                    created_at_ms INTEGER NOT NULL DEFAULT 0
                );
                CREATE INDEX IF NOT EXISTS idx_ai_audit_created
                    ON ai_audit(created_at_ms DESC);
                CREATE TABLE IF NOT EXISTS ai_reports (
                    id TEXT PRIMARY KEY,
                    conversation_id TEXT NOT NULL DEFAULT '',
                    title TEXT NOT NULL DEFAULT '',
                    problem TEXT NOT NULL DEFAULT '',
                    root_cause TEXT NOT NULL DEFAULT '',
                    summary TEXT NOT NULL DEFAULT '',
                    content TEXT NOT NULL DEFAULT '',
                    related_alert_ids_json TEXT NOT NULL DEFAULT '[]',
                    related_history_ids_json TEXT NOT NULL DEFAULT '[]',
                    created_at_ms INTEGER NOT NULL DEFAULT 0
                );
                CREATE INDEX IF NOT EXISTS idx_ai_reports_created
                    ON ai_reports(created_at_ms DESC);
                CREATE TABLE IF NOT EXISTS ai_diagnostics (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    run_id TEXT NOT NULL DEFAULT '',
                    conversation_id TEXT NOT NULL DEFAULT '',
                    kind TEXT NOT NULL DEFAULT '',
                    message TEXT NOT NULL DEFAULT '',
                    detail_json TEXT NOT NULL DEFAULT '{}',
                    created_at_ms INTEGER NOT NULL DEFAULT 0
                );
                CREATE INDEX IF NOT EXISTS idx_ai_diagnostics_created
                    ON ai_diagnostics(id DESC);
                "#,
            )
            .map_err(|error| format!("初始化 AI 数据库失败: {error}"))?;
        // Migrate databases created before context compaction introduced the
        // `active` flag on messages.
        let columns = {
            let mut statement = connection
                .prepare("PRAGMA table_info(ai_messages)")
                .map_err(|error| format!("检查 AI 数据库结构失败: {error}"))?;
            statement
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|error| format!("检查 AI 数据库结构失败: {error}"))?
                .filter_map(Result::ok)
                .collect::<Vec<_>>()
        };
        if !columns.iter().any(|column| column == "active") {
            connection
                .execute(
                    "ALTER TABLE ai_messages ADD COLUMN active INTEGER NOT NULL DEFAULT 1",
                    [],
                )
                .map_err(|error| format!("升级 AI 数据库失败: {error}"))?;
        }
        if !columns.iter().any(|column| column == "attachments_json") {
            connection
                .execute(
                    "ALTER TABLE ai_messages ADD COLUMN attachments_json TEXT NOT NULL DEFAULT '[]'",
                    [],
                )
                .map_err(|error| format!("升级 AI 数据库失败: {error}"))?;
        }
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    // ------------------------------------------------------------------
    // Conversations & messages

    pub fn create_conversation(&self, title: &str) -> Result<String, String> {
        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        let title = title.chars().take(48).collect::<String>();
        self.lock()
            .execute(
                "INSERT INTO ai_conversations (id, title, created_at_ms, updated_at_ms) \
                 VALUES (?1, ?2, ?3, ?3)",
                params![id, title, now],
            )
            .map_err(|error| format!("创建会话失败: {error}"))?;
        Ok(id)
    }

    pub fn conversation_exists(&self, id: &str) -> bool {
        self.lock()
            .query_row(
                "SELECT 1 FROM ai_conversations WHERE id = ?1",
                params![id],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    pub fn touch_conversation(&self, id: &str) {
        let _ = self.lock().execute(
            "UPDATE ai_conversations SET updated_at_ms = ?2 WHERE id = ?1",
            params![id, now_ms()],
        );
    }

    pub fn append_message(
        &self,
        conversation_id: &str,
        role: &str,
        content: &str,
        tool_calls: Option<&Vec<AiToolCallRecord>>,
        tool_call_id: Option<&str>,
        name: Option<&str>,
    ) -> Result<AiMessageDto, String> {
        self.append_message_with_attachments(
            conversation_id,
            role,
            content,
            tool_calls,
            tool_call_id,
            name,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_message_with_attachments(
        &self,
        conversation_id: &str,
        role: &str,
        content: &str,
        tool_calls: Option<&Vec<AiToolCallRecord>>,
        tool_call_id: Option<&str>,
        name: Option<&str>,
        attachments: Option<&[AiAttachment]>,
    ) -> Result<AiMessageDto, String> {
        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        let tool_calls_json = tool_calls
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| format!("序列化工具调用失败: {error}"))?;
        let attachments_vec = attachments.unwrap_or(&[]).to_vec();
        let attachments_json = serde_json::to_string(&attachments_vec)
            .map_err(|error| format!("序列化图片附件失败: {error}"))?;
        self.lock()
            .execute(
                "INSERT INTO ai_messages \
                 (id, conversation_id, role, content, tool_calls_json, tool_call_id, name, attachments_json, created_at_ms) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id,
                    conversation_id,
                    role,
                    content,
                    tool_calls_json,
                    tool_call_id,
                    name,
                    attachments_json,
                    now
                ],
            )
            .map_err(|error| format!("保存消息失败: {error}"))?;
        self.touch_conversation(conversation_id);
        Ok(AiMessageDto {
            id,
            conversation_id: conversation_id.to_owned(),
            role: role.to_owned(),
            content: content.to_owned(),
            tool_calls: tool_calls.cloned().unwrap_or_default(),
            tool_call_id: tool_call_id.map(str::to_owned),
            name: name.map(str::to_owned),
            attachments: attachments_vec,
            created_at_ms: now,
        })
    }

    fn row_to_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<AiMessageDto> {
        let tool_calls_json: Option<String> = row.get("tool_calls_json")?;
        let tool_calls = tool_calls_json
            .and_then(|raw| serde_json::from_str::<Vec<AiToolCallRecord>>(&raw).ok())
            .unwrap_or_default();
        let attachments_json: Option<String> = row.get("attachments_json")?;
        let attachments = attachments_json
            .and_then(|raw| serde_json::from_str::<Vec<AiAttachment>>(&raw).ok())
            .unwrap_or_default();
        Ok(AiMessageDto {
            id: row.get("id")?,
            conversation_id: row.get("conversation_id")?,
            role: row.get("role")?,
            content: row.get("content")?,
            tool_calls,
            tool_call_id: row.get("tool_call_id")?,
            name: row.get("name")?,
            attachments,
            created_at_ms: row.get("created_at_ms")?,
        })
    }

    fn query_messages(&self, conversation_id: &str, active_only: bool) -> Vec<AiMessageDto> {
        let connection = self.lock();
        let sql = if active_only {
            "SELECT id, conversation_id, role, content, tool_calls_json, tool_call_id, name, attachments_json, created_at_ms \
             FROM ai_messages WHERE conversation_id = ?1 AND active = 1 ORDER BY created_at_ms ASC, rowid ASC"
        } else {
            "SELECT id, conversation_id, role, content, tool_calls_json, tool_call_id, name, attachments_json, created_at_ms \
             FROM ai_messages WHERE conversation_id = ?1 ORDER BY created_at_ms ASC, rowid ASC"
        };
        let Ok(mut statement) = connection.prepare(sql) else {
            return Vec::new();
        };
        let rows = statement
            .query_map(params![conversation_id], Self::row_to_message)
            .ok();
        rows.map(|iter| iter.flatten().collect())
            .unwrap_or_default()
    }

    /// All messages of a conversation, including compacted history (UI view).
    pub fn conversation_messages(&self, conversation_id: &str) -> Vec<AiMessageDto> {
        self.query_messages(conversation_id, false)
    }

    /// Messages currently active in the model context.
    pub fn active_conversation_messages(&self, conversation_id: &str) -> Vec<AiMessageDto> {
        self.query_messages(conversation_id, true)
    }

    /// Mark older messages inactive and insert a summary message carrying their
    /// essential content in the model context.
    pub fn compact_conversation_messages(
        &self,
        conversation_id: &str,
        compacted_ids: &[String],
        summary: &str,
        summary_timestamp_ms: i64,
    ) -> Result<AiMessageDto, String> {
        let mut connection = self.lock();
        let transaction = connection
            .transaction()
            .map_err(|error| format!("开始压缩事务失败: {error}"))?;
        for id in compacted_ids {
            transaction
                .execute(
                    "UPDATE ai_messages SET active = 0 WHERE id = ?1 AND conversation_id = ?2",
                    params![id, conversation_id],
                )
                .map_err(|error| format!("标记已压缩消息失败: {error}"))?;
        }
        let id = Uuid::new_v4().to_string();
        transaction
            .execute(
                "INSERT INTO ai_messages \
                 (id, conversation_id, role, content, tool_calls_json, tool_call_id, name, active, created_at_ms) \
                 VALUES (?1, ?2, 'summary', ?3, NULL, NULL, NULL, 1, ?4)",
                params![id, conversation_id, summary, summary_timestamp_ms],
            )
            .map_err(|error| format!("保存上下文摘要失败: {error}"))?;
        transaction
            .execute(
                "UPDATE ai_conversations SET updated_at_ms = ?2 WHERE id = ?1",
                params![conversation_id, now_ms()],
            )
            .map_err(|error| format!("更新会话时间失败: {error}"))?;
        transaction
            .commit()
            .map_err(|error| format!("提交压缩事务失败: {error}"))?;
        Ok(AiMessageDto {
            id,
            conversation_id: conversation_id.to_owned(),
            role: "summary".to_owned(),
            content: summary.to_owned(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            name: None,
            attachments: Vec::new(),
            created_at_ms: summary_timestamp_ms,
        })
    }

    pub fn list_conversations(&self) -> Vec<AiConversationSummary> {
        let connection = self.lock();
        let Ok(mut statement) = connection.prepare(
            "SELECT c.id, c.title, c.created_at_ms, c.updated_at_ms, \
                    (SELECT COUNT(*) FROM ai_messages m WHERE m.conversation_id = c.id) \
             FROM ai_conversations c ORDER BY c.updated_at_ms DESC",
        ) else {
            return Vec::new();
        };
        let rows = statement
            .query_map([], |row| {
                Ok(AiConversationSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    created_at_ms: row.get(2)?,
                    updated_at_ms: row.get(3)?,
                    message_count: row.get(4)?,
                })
            })
            .ok();
        rows.map(|iter| iter.flatten().collect())
            .unwrap_or_default()
    }

    pub fn get_conversation(&self, conversation_id: &str) -> Option<AiConversationDetail> {
        let connection = self.lock();
        let header = connection
            .query_row(
                "SELECT id, title, created_at_ms, updated_at_ms FROM ai_conversations WHERE id = ?1",
                params![conversation_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()
            .ok()
            .flatten()?;
        drop(connection);
        Some(AiConversationDetail {
            id: header.0,
            title: header.1,
            created_at_ms: header.2,
            updated_at_ms: header.3,
            messages: self.conversation_messages(conversation_id),
        })
    }

    pub fn delete_conversation(&self, conversation_id: &str) -> Result<(), String> {
        let connection = self.lock();
        connection
            .execute(
                "DELETE FROM ai_messages WHERE conversation_id = ?1",
                params![conversation_id],
            )
            .map_err(|error| format!("删除会话消息失败: {error}"))?;
        connection
            .execute(
                "DELETE FROM ai_conversations WHERE id = ?1",
                params![conversation_id],
            )
            .map_err(|error| format!("删除会话失败: {error}"))?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Audit

    pub fn insert_audit(&self, record: &AiAuditInsert) -> Result<i64, String> {
        let connection = self.lock();
        connection
            .execute(
                "INSERT INTO ai_audit \
                 (run_id, conversation_id, call_id, tool_name, feature, risk, sensitive, \
                  arguments_json, result, status, approved, caller, elapsed_ms, created_at_ms) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    record.run_id,
                    record.conversation_id,
                    record.call_id,
                    record.tool_name,
                    record.feature,
                    record.risk,
                    if record.sensitive { 1 } else { 0 },
                    record.arguments,
                    record.result,
                    record.status,
                    record.approved.map(|value| if value { 1 } else { 0 }),
                    record.caller,
                    record.elapsed_ms as i64,
                    now_ms(),
                ],
            )
            .map_err(|error| format!("写入 AI 审计失败: {error}"))?;
        Ok(connection.last_insert_rowid())
    }

    pub fn list_audit(&self, limit: u32) -> Vec<AiAuditRecord> {
        let limit = limit.clamp(1, 2000);
        let connection = self.lock();
        let Ok(mut statement) = connection.prepare(
            "SELECT id, run_id, conversation_id, call_id, tool_name, feature, risk, sensitive, \
                    arguments_json, result, status, approved, caller, elapsed_ms, created_at_ms \
             FROM ai_audit ORDER BY id DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        let rows = statement
            .query_map(params![limit], |row| {
                let arguments_json: String = row.get(8)?;
                let arguments = serde_json::from_str::<Value>(&arguments_json)
                    .unwrap_or(Value::String(arguments_json));
                let approved: Option<i64> = row.get(11)?;
                Ok(AiAuditRecord {
                    id: row.get(0)?,
                    run_id: row.get(1)?,
                    conversation_id: row.get(2)?,
                    call_id: row.get(3)?,
                    tool_name: row.get(4)?,
                    feature: row.get(5)?,
                    risk: row.get(6)?,
                    sensitive: row.get::<_, i64>(7)? != 0,
                    arguments,
                    result: row.get(9)?,
                    status: row.get(10)?,
                    approved: approved.map(|value| value != 0),
                    caller: row.get(12)?,
                    elapsed_ms: row.get::<_, i64>(13)?.max(0) as u64,
                    created_at_ms: row.get(14)?,
                })
            })
            .ok();
        rows.map(|iter| iter.flatten().collect())
            .unwrap_or_default()
    }

    // ------------------------------------------------------------------
    // Diagnostics (run errors/troubleshooting logs)

    pub fn insert_diagnostic(
        &self,
        run_id: &str,
        conversation_id: &str,
        kind: &str,
        message: &str,
        detail: &Value,
    ) -> Result<i64, String> {
        let detail_json = serde_json::to_string(detail)
            .map_err(|error| format!("序列化诊断详情失败: {error}"))?;
        let connection = self.lock();
        connection
            .execute(
                "INSERT INTO ai_diagnostics \
                 (run_id, conversation_id, kind, message, detail_json, created_at_ms) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    run_id,
                    conversation_id,
                    kind,
                    message,
                    detail_json,
                    now_ms()
                ],
            )
            .map_err(|error| format!("写入 AI 诊断日志失败: {error}"))?;
        Ok(connection.last_insert_rowid())
    }

    pub fn list_diagnostics(&self, limit: u32) -> Vec<AiDiagnosticRecord> {
        let limit = limit.clamp(1, 500);
        let connection = self.lock();
        let Ok(mut statement) = connection.prepare(
            "SELECT id, run_id, conversation_id, kind, message, detail_json, created_at_ms \
             FROM ai_diagnostics ORDER BY id DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        let rows = statement
            .query_map(params![limit], |row| {
                let detail_json: String = row.get(5)?;
                let detail = serde_json::from_str::<Value>(&detail_json)
                    .unwrap_or(Value::String(detail_json));
                Ok(AiDiagnosticRecord {
                    id: row.get(0)?,
                    run_id: row.get(1)?,
                    conversation_id: row.get(2)?,
                    kind: row.get(3)?,
                    message: row.get(4)?,
                    detail,
                    created_at_ms: row.get(6)?,
                })
            })
            .ok();
        rows.map(|iter| iter.flatten().collect())
            .unwrap_or_default()
    }

    pub fn clear_diagnostics(&self) -> Result<(), String> {
        self.lock()
            .execute("DELETE FROM ai_diagnostics", [])
            .map_err(|error| format!("清空 AI 诊断日志失败: {error}"))?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Reports

    pub fn save_report(
        &self,
        conversation_id: &str,
        input: &AiReportInput,
    ) -> Result<AiReportDetail, String> {
        let id = Uuid::new_v4().to_string();
        let now = now_ms();
        let title = if input.title.trim().is_empty() {
            let problem = input.problem.trim();
            if problem.is_empty() {
                "诊断报告".to_owned()
            } else {
                problem.chars().take(48).collect()
            }
        } else {
            input.title.trim().to_owned()
        };
        let alerts_json = serde_json::to_string(&input.related_alert_ids)
            .map_err(|error| format!("序列化告警引用失败: {error}"))?;
        let history_json = serde_json::to_string(&input.related_history_ids)
            .map_err(|error| format!("序列化历史引用失败: {error}"))?;
        self.lock()
            .execute(
                "INSERT INTO ai_reports \
                 (id, conversation_id, title, problem, root_cause, summary, content, \
                  related_alert_ids_json, related_history_ids_json, created_at_ms) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id,
                    conversation_id,
                    title,
                    input.problem.trim(),
                    input.root_cause.trim(),
                    input.summary.trim(),
                    input.content.trim(),
                    alerts_json,
                    history_json,
                    now,
                ],
            )
            .map_err(|error| format!("保存诊断报告失败: {error}"))?;
        Ok(AiReportDetail {
            id,
            conversation_id: conversation_id.to_owned(),
            title,
            problem: input.problem.trim().to_owned(),
            root_cause: input.root_cause.trim().to_owned(),
            summary: input.summary.trim().to_owned(),
            content: input.content.trim().to_owned(),
            related_alert_ids: input.related_alert_ids.clone(),
            related_history_ids: input.related_history_ids.clone(),
            created_at_ms: now,
        })
    }

    pub fn list_reports(&self, query: Option<&str>) -> Vec<AiReportSummary> {
        let connection = self.lock();
        let filter = query.map(str::trim).filter(|value| !value.is_empty());
        let (sql, pattern) = match filter {
            Some(text) => (
                "SELECT id, conversation_id, title, problem, root_cause, summary, \
                        related_alert_ids_json, related_history_ids_json, created_at_ms \
                 FROM ai_reports \
                 WHERE title LIKE ?1 OR problem LIKE ?1 OR root_cause LIKE ?1 \
                    OR summary LIKE ?1 OR content LIKE ?1 \
                 ORDER BY created_at_ms DESC LIMIT 200",
                format!("%{text}%"),
            ),
            None => (
                "SELECT id, conversation_id, title, problem, root_cause, summary, \
                        related_alert_ids_json, related_history_ids_json, created_at_ms \
                 FROM ai_reports ORDER BY created_at_ms DESC LIMIT 200",
                String::new(),
            ),
        };
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<AiReportSummary> {
            let alerts_json: String = row.get(6)?;
            let history_json: String = row.get(7)?;
            Ok(AiReportSummary {
                id: row.get(0)?,
                conversation_id: row.get(1)?,
                title: row.get(2)?,
                problem: row.get(3)?,
                root_cause: row.get(4)?,
                summary: row.get(5)?,
                related_alert_ids: serde_json::from_str(&alerts_json).unwrap_or_default(),
                related_history_ids: serde_json::from_str(&history_json).unwrap_or_default(),
                created_at_ms: row.get(8)?,
            })
        };
        if filter.is_some() {
            let Ok(mut statement) = connection.prepare(sql) else {
                return Vec::new();
            };
            let rows = statement.query_map(params![pattern], map_row).ok();
            rows.map(|iter| iter.flatten().collect())
                .unwrap_or_default()
        } else {
            let Ok(mut statement) = connection.prepare(sql) else {
                return Vec::new();
            };
            let rows = statement.query_map([], map_row).ok();
            rows.map(|iter| iter.flatten().collect())
                .unwrap_or_default()
        }
    }

    pub fn get_report(&self, id: &str) -> Option<AiReportDetail> {
        self.lock()
            .query_row(
                "SELECT id, conversation_id, title, problem, root_cause, summary, content, \
                        related_alert_ids_json, related_history_ids_json, created_at_ms \
                 FROM ai_reports WHERE id = ?1",
                params![id],
                |row| {
                    let alerts_json: String = row.get(7)?;
                    let history_json: String = row.get(8)?;
                    Ok(AiReportDetail {
                        id: row.get(0)?,
                        conversation_id: row.get(1)?,
                        title: row.get(2)?,
                        problem: row.get(3)?,
                        root_cause: row.get(4)?,
                        summary: row.get(5)?,
                        content: row.get(6)?,
                        related_alert_ids: serde_json::from_str(&alerts_json).unwrap_or_default(),
                        related_history_ids: serde_json::from_str(&history_json)
                            .unwrap_or_default(),
                        created_at_ms: row.get(9)?,
                    })
                },
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn delete_report(&self, id: &str) -> Result<(), String> {
        self.lock()
            .execute("DELETE FROM ai_reports WHERE id = ?1", params![id])
            .map_err(|error| format!("删除诊断报告失败: {error}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_conversation_messages_and_reports() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = AiStore::open(dir.path()).expect("store");
        let conversation = store.create_conversation("展厅主机时间异常").expect("conv");
        store
            .append_message(
                &conversation,
                "user",
                "展厅主机时间有问题",
                None,
                None,
                None,
            )
            .expect("user message");
        let calls = vec![AiToolCallRecord {
            id: "call_1".to_owned(),
            name: "ssh_execute".to_owned(),
            arguments: r#"{"target":"展厅主机"}"#.to_owned(),
        }];
        store
            .append_message(&conversation, "assistant", "", Some(&calls), None, None)
            .expect("assistant");
        store
            .append_message(
                &conversation,
                "tool",
                r#"{"stdout":"ok"}"#,
                None,
                Some("call_1"),
                Some("ssh_execute"),
            )
            .expect("tool");

        let detail = store.get_conversation(&conversation).expect("detail");
        assert_eq!(detail.messages.len(), 3);
        assert_eq!(detail.messages[1].tool_calls.len(), 1);
        assert_eq!(detail.messages[1].tool_calls[0].name, "ssh_execute");
        assert_eq!(detail.messages[2].tool_call_id.as_deref(), Some("call_1"));

        let report = store
            .save_report(
                &conversation,
                &AiReportInput {
                    title: "展厅主机 NTP 偏移".to_owned(),
                    problem: "时间不准".to_owned(),
                    root_cause: "ntpd 未运行".to_owned(),
                    summary: "启动 ntpd 后恢复".to_owned(),
                    content: "## 证据\n- date 输出偏差 5 分钟".to_owned(),
                    related_alert_ids: vec!["alert-1".to_owned()],
                    related_history_ids: vec!["run-1".to_owned()],
                },
            )
            .expect("report");
        let found = store.list_reports(Some("NTP"));
        assert_eq!(found.len(), 1);
        let fetched = store.get_report(&report.id).expect("report detail");
        assert_eq!(fetched.root_cause, "ntpd 未运行");
        assert_eq!(fetched.related_history_ids, vec!["run-1"]);
        assert!(store.list_reports(Some("不存在")).is_empty());
    }

    #[test]
    fn compacts_older_messages_into_active_summary() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = AiStore::open(dir.path()).expect("store");
        let conversation = store.create_conversation("compress").expect("conv");
        for index in 0..6 {
            store
                .append_message(
                    &conversation,
                    if index % 2 == 0 { "user" } else { "assistant" },
                    &format!("message-{index}"),
                    None,
                    None,
                    None,
                )
                .expect("message");
        }
        let active = store.active_conversation_messages(&conversation);
        assert_eq!(active.len(), 6);
        let compacted_ids: Vec<String> = active[..3].iter().map(|m| m.id.clone()).collect();
        let timestamp = active[3].created_at_ms.saturating_sub(1);
        let summary = store
            .compact_conversation_messages(&conversation, &compacted_ids, "摘要内容", timestamp)
            .expect("compact");
        assert_eq!(summary.role, "summary");
        let active_after = store.active_conversation_messages(&conversation);
        assert_eq!(active_after.len(), 4);
        assert_eq!(active_after[0].role, "summary");
        assert_eq!(active_after[0].content, "摘要内容");
        assert_eq!(active_after[1].content, "message-3");
        let all = store.conversation_messages(&conversation);
        assert_eq!(all.len(), 7);
    }

    #[test]
    fn records_lists_and_clears_diagnostics() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = AiStore::open(dir.path()).expect("store");
        store
            .insert_diagnostic(
                "run-1",
                "conv-1",
                "empty_response",
                "模型未返回任何内容",
                &serde_json::json!({"protocol":"anthropic","model":"m"}),
            )
            .expect("diagnostic");
        let records = store.list_diagnostics(10);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].kind, "empty_response");
        assert_eq!(records[0].message, "模型未返回任何内容");
        assert_eq!(records[0].detail["protocol"], "anthropic");
        store.clear_diagnostics().expect("clear");
        assert!(store.list_diagnostics(10).is_empty());
    }

    #[test]
    fn records_and_reads_audit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = AiStore::open(dir.path()).expect("store");
        store
            .insert_audit(&AiAuditInsert {
                run_id: "run-1".to_owned(),
                conversation_id: "conv-1".to_owned(),
                call_id: "call-1".to_owned(),
                tool_name: "ssha_execute".to_owned(),
                feature: "ssh".to_owned(),
                risk: "write".to_owned(),
                sensitive: true,
                arguments: r#"{"target":"展厅主机"}"#.to_owned(),
                result: "ok".to_owned(),
                status: "ok".to_owned(),
                approved: Some(true),
                caller: "assistant".to_owned(),
                elapsed_ms: 123,
            })
            .expect("audit");
        let records = store.list_audit(10);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].tool_name, "ssha_execute");
        assert_eq!(records[0].approved, Some(true));
        assert!(records[0].sensitive);
        assert_eq!(records[0].arguments["target"], "展厅主机");
    }

    #[test]
    fn persists_message_attachments() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = AiStore::open(dir.path()).expect("store");
        let conversation = store.create_conversation("图片会话").expect("conv");
        let attachments = vec![AiAttachment {
            name: "shot.png".to_owned(),
            media_type: "image/png".to_owned(),
            data_base64: "iVBORw==".to_owned(),
        }];
        store
            .append_message_with_attachments(
                &conversation,
                "user",
                "看这张图",
                None,
                None,
                None,
                Some(attachments.as_slice()),
            )
            .expect("message");
        let detail = store.get_conversation(&conversation).expect("detail");
        assert_eq!(detail.messages.len(), 1);
        assert_eq!(detail.messages[0].attachments.len(), 1);
        assert_eq!(detail.messages[0].attachments[0].media_type, "image/png");
        assert_eq!(detail.messages[0].attachments[0].data_base64, "iVBORw==");
    }
}
