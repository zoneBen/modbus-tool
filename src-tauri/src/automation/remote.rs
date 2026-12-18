use std::time::Duration;

use super::model::{OnlineTaskDto, OnlineTaskPage};
use crate::tools::model::{ToolErrorDto, ToolResult};

const MAX_HISTORY_UPLOAD_BYTES: usize = 300 * 1024 * 1024;

/// Trim the configured task server URL. There is no built-in default: users
/// configure their own server address in 设置 → 自动化.
fn base_url(server_url: &str) -> ToolResult<&str> {
    let trimmed = server_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(ToolErrorDto::new(
            "remoteServerUrlRequired",
            "未配置任务服务器地址，请先在 设置 → 自动化 中填写服务器地址",
        ));
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err(ToolErrorDto::new(
            "remoteServerUrlInvalid",
            "任务服务器地址必须以 http:// 或 https:// 开头",
        ));
    }
    Ok(trimmed)
}

fn client(timeout: Duration) -> ToolResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|error| ToolErrorDto::new("remoteClient", error.to_string()))
}

pub async fn fetch_online_tasks(server_url: &str) -> ToolResult<Vec<OnlineTaskDto>> {
    let base = base_url(server_url)?;
    let url = format!("{base}/api/v1/tasks");
    let response = client(Duration::from_secs(10))?
        .get(&url)
        .send()
        .await
        .map_err(|error| ToolErrorDto::new("remoteTasks", error.to_string()))?;
    if !response.status().is_success() {
        return Err(ToolErrorDto::new(
            "remoteTasks",
            format!("远端任务列表返回 HTTP {}", response.status()),
        ));
    }
    let page: OnlineTaskPage = response
        .json()
        .await
        .map_err(|error| ToolErrorDto::new("remoteTasks", error.to_string()))?;
    Ok(page.data)
}

pub async fn download_bytes(url: &str) -> ToolResult<Vec<u8>> {
    let response = client(Duration::from_secs(300))?
        .get(url)
        .send()
        .await
        .map_err(|error| ToolErrorDto::new("remoteDownload", error.to_string()))?;
    if !response.status().is_success() {
        return Err(ToolErrorDto::new(
            "remoteDownload",
            format!("下载任务包失败: HTTP {}", response.status()),
        ));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| ToolErrorDto::new("remoteDownload", error.to_string()))?;
    Ok(bytes.to_vec())
}

pub async fn fetch_announcements(server_url: &str) -> ToolResult<serde_json::Value> {
    let base = base_url(server_url)?;
    let url = format!("{base}/api/v1/announcements");
    let response = client(Duration::from_secs(10))?
        .get(&url)
        .send()
        .await
        .map_err(|error| ToolErrorDto::new("remoteAnnouncements", error.to_string()))?;
    if !response.status().is_success() {
        return Err(ToolErrorDto::new(
            "remoteAnnouncements",
            format!("公告服务返回 HTTP {}", response.status()),
        ));
    }
    response
        .json()
        .await
        .map_err(|error| ToolErrorDto::new("remoteAnnouncements", error.to_string()))
}

pub async fn upload_history_package(
    server_url: &str,
    zip_bytes: Vec<u8>,
    history_id: &str,
    project_id: &str,
    task_code: &str,
    project_name: &str,
) -> ToolResult<()> {
    if zip_bytes.len() > MAX_HISTORY_UPLOAD_BYTES {
        return Err(ToolErrorDto::new(
            "remoteUpload",
            format!(
                "打包后 {:.2}MB > 300MB，不上传",
                zip_bytes.len() as f64 / 1_000_000.0
            ),
        ));
    }
    let base = base_url(server_url)?;
    let url = format!("{base}/api/v1/complete-upload");
    let client = client(Duration::from_secs(60))?;
    let filename = format!("{history_id}-complete.zip");
    let mut last_error = String::new();
    for attempt in 0..=3u32 {
        let part = reqwest::multipart::Part::bytes(zip_bytes.clone())
            .file_name(filename.clone())
            .mime_str("application/zip")
            .map_err(|error| ToolErrorDto::new("remoteUpload", error.to_string()))?;
        let form = reqwest::multipart::Form::new()
            .part("file", part)
            .text("history_id", history_id.to_owned())
            .text("project_id", project_id.to_owned())
            .text("task_code", task_code.to_owned())
            .text("project_name", project_name.to_owned());
        match client.post(&url).multipart(form).send().await {
            Ok(response) if response.status().is_success() => return Ok(()),
            Ok(response) => {
                last_error = format!("HTTP {}", response.status());
            }
            Err(error) => {
                last_error = error.to_string();
            }
        }
        if attempt < 3 {
            tokio::time::sleep(Duration::from_secs(1u64 << attempt)).await;
        }
    }
    Err(ToolErrorDto::new(
        "remoteUpload",
        format!("完整数据包上传失败: {last_error}"),
    ))
}
