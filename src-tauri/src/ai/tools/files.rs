//! Basic local filesystem tools: text read/write/edit, copy, move and delete.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use encoding_rs::{Encoding, GB18030};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::model::{ToolFeature, ToolRisk};
use super::super::runtime::{AiRuntime, ToolCallCtx};
use super::{ToolDef, parse_args};

const MAX_TEXT_BYTES: u64 = 16 * 1024 * 1024;

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "file_read_text",
            description: "Read a local text file with optional encoding (auto detects UTF-8/UTF-16 BOM and falls back to GB18030) and line range. Returns content with line numbers metadata. Prefer absolute paths.",
            feature: ToolFeature::LocalFiles,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Local file path (absolute path recommended)" },
                        "encoding": { "type": "string", "description": "Text encoding such as auto, utf-8, utf-16le, utf-16be, gbk, gb18030; default auto" },
                        "startLine": { "type": "integer", "minimum": 1, "default": 1, "description": "1-based first line to return" },
                        "maxLines": { "type": "integer", "minimum": 1, "maximum": 5000, "default": 400, "description": "Maximum number of lines to return" }
                    },
                    "required": ["path"]
                })
            },
        },
        ToolDef {
            name: "file_write_text",
            description: "Write or append UTF-8 text to a local file (requires confirmation). Parent directories are created by default.",
            feature: ToolFeature::LocalFiles,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Local file path (absolute path recommended)" },
                        "content": { "type": "string", "description": "Text content to write" },
                        "mode": { "type": "string", "enum": ["overwrite", "append"], "default": "overwrite" },
                        "createParents": { "type": "boolean", "default": true }
                    },
                    "required": ["path", "content"]
                })
            },
        },
        ToolDef {
            name: "file_edit_text",
            description: "Replace exact text in a local text file while preserving its encoding (requires confirmation). By default the search must match exactly once; set replaceAll=true to replace every occurrence.",
            feature: ToolFeature::LocalFiles,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "search": { "type": "string", "description": "Exact text to find" },
                        "replace": { "type": "string", "description": "Replacement text" },
                        "replaceAll": { "type": "boolean", "default": false },
                        "encoding": { "type": "string", "description": "Optional encoding override; default auto" }
                    },
                    "required": ["path", "search", "replace"]
                })
            },
        },
        ToolDef {
            name: "file_copy",
            description: "Copy a local file or directory recursively to a destination path (requires confirmation). Fails if destination exists unless overwrite=true.",
            feature: ToolFeature::LocalFiles,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "source": { "type": "string" },
                        "destination": { "type": "string" },
                        "overwrite": { "type": "boolean", "default": false }
                    },
                    "required": ["source", "destination"]
                })
            },
        },
        ToolDef {
            name: "file_move",
            description: "Move or rename a local file or directory (requires confirmation). Fails if destination exists unless overwrite=true; falls back to copy+delete across volumes.",
            feature: ToolFeature::LocalFiles,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "source": { "type": "string" },
                        "destination": { "type": "string" },
                        "overwrite": { "type": "boolean", "default": false }
                    },
                    "required": ["source", "destination"]
                })
            },
        },
        ToolDef {
            name: "file_delete",
            description: "Delete a local file or directory (sensitive: requires confirmation). Deleting a non-empty directory requires recursive=true.",
            feature: ToolFeature::LocalFiles,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "recursive": { "type": "boolean", "default": false, "description": "Required to delete a directory recursively" }
                    },
                    "required": ["path"]
                })
            },
        },
    ]
}

pub async fn dispatch(
    _runtime: &AiRuntime,
    _ctx: &ToolCallCtx<'_>,
    name: &str,
    args: Value,
) -> Option<Result<Value, String>> {
    let result = match name {
        "file_read_text" => read_text(args),
        "file_write_text" => write_text(args),
        "file_edit_text" => edit_text(args),
        "file_copy" => copy_file(args),
        "file_move" => move_file(args),
        "file_delete" => delete_file(args),
        _ => return None,
    };
    Some(result)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadTextArgs {
    path: String,
    #[serde(default)]
    encoding: Option<String>,
    #[serde(default)]
    start_line: Option<u32>,
    #[serde(default)]
    max_lines: Option<u32>,
}

pub(crate) fn resolve_local_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("路径不能为空".to_owned());
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .map_err(|error| format!("无法解析相对路径: {error}"))
    }
}

struct DecodedText {
    text: String,
    encoding: String,
    lossy: bool,
    had_bom: bool,
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let units: Vec<u16> = (0..bytes.len() / 2)
        .map(|index| {
            let pair = [bytes[index * 2], bytes[index * 2 + 1]];
            if little_endian {
                u16::from_le_bytes(pair)
            } else {
                u16::from_be_bytes(pair)
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_text(bytes: &[u8], requested: &str) -> Result<DecodedText, String> {
    let wanted = requested.trim().to_ascii_lowercase();
    let utf8_bom = bytes.starts_with(&[0xef, 0xbb, 0xbf]);
    let utf16le_bom = bytes.starts_with(&[0xff, 0xfe]);
    let utf16be_bom = bytes.starts_with(&[0xfe, 0xff]);
    if wanted.is_empty() || wanted == "auto" {
        if utf8_bom {
            let (text, _, lossy) = encoding_rs::UTF_8.decode(bytes);
            return Ok(DecodedText {
                text: text.into_owned(),
                encoding: "utf-8".to_owned(),
                lossy,
                had_bom: true,
            });
        }
        if utf16le_bom {
            let body = &bytes[2..];
            return Ok(DecodedText {
                text: decode_utf16(body, true),
                encoding: "utf-16le".to_owned(),
                lossy: !body.len().is_multiple_of(2),
                had_bom: true,
            });
        }
        if utf16be_bom {
            let body = &bytes[2..];
            return Ok(DecodedText {
                text: decode_utf16(body, false),
                encoding: "utf-16be".to_owned(),
                lossy: !body.len().is_multiple_of(2),
                had_bom: true,
            });
        }
        if let Ok(text) = std::str::from_utf8(bytes) {
            return Ok(DecodedText {
                text: text.to_owned(),
                encoding: "utf-8".to_owned(),
                lossy: false,
                had_bom: false,
            });
        }
        let (text, _, lossy) = GB18030.decode(bytes);
        return Ok(DecodedText {
            text: text.into_owned(),
            encoding: "gb18030".to_owned(),
            lossy,
            had_bom: false,
        });
    }
    let label = match wanted.as_str() {
        "utf8" | "utf-8" => "utf-8",
        "utf16" | "utf16le" | "utf-16" | "utf-16le" => "utf-16le",
        "utf16be" | "utf-16be" => "utf-16be",
        other => other,
    };
    if label == "utf-16le" || label == "utf-16be" {
        let little = label == "utf-16le";
        let had_bom = if little { utf16le_bom } else { utf16be_bom };
        let body = if had_bom { &bytes[2..] } else { bytes };
        return Ok(DecodedText {
            text: decode_utf16(body, little),
            encoding: label.to_owned(),
            lossy: !body.len().is_multiple_of(2),
            had_bom,
        });
    }
    if label == "utf-8" {
        let (text, _, lossy) = encoding_rs::UTF_8.decode(bytes);
        return Ok(DecodedText {
            text: text.into_owned(),
            encoding: "utf-8".to_owned(),
            lossy,
            had_bom: utf8_bom,
        });
    }
    let encoding = Encoding::for_label(label.as_bytes())
        .ok_or_else(|| format!("不支持的文本编码: {requested}"))?;
    let (text, _, lossy) = encoding.decode(bytes);
    Ok(DecodedText {
        text: text.into_owned(),
        encoding: encoding.name().to_ascii_lowercase(),
        lossy,
        had_bom: false,
    })
}

fn encode_text(text: &str, encoding: &str, had_bom: bool) -> Result<Vec<u8>, String> {
    match encoding {
        "utf-16le" => {
            let mut out = Vec::new();
            if had_bom {
                out.extend_from_slice(&[0xff, 0xfe]);
            }
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            Ok(out)
        }
        "utf-16be" => {
            let mut out = Vec::new();
            if had_bom {
                out.extend_from_slice(&[0xfe, 0xff]);
            }
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
            Ok(out)
        }
        "utf-8" => {
            let mut out = Vec::new();
            if had_bom {
                out.extend_from_slice(&[0xef, 0xbb, 0xbf]);
            }
            out.extend_from_slice(text.as_bytes());
            Ok(out)
        }
        other => {
            let encoding = Encoding::for_label(other.as_bytes())
                .ok_or_else(|| format!("不支持的文本编码: {other}"))?;
            let (bytes, _, had_errors) = encoding.encode(text);
            if had_errors {
                return Err(format!("部分字符无法用 {other} 编码写回文件"));
            }
            Ok(bytes.into_owned())
        }
    }
}

fn read_text(args: Value) -> Result<Value, String> {
    let input: ReadTextArgs = parse_args(args)?;
    let path = resolve_local_path(&input.path)?;
    let metadata =
        fs::metadata(&path).map_err(|error| format!("读取文件失败 {}: {error}", path.display()))?;
    if metadata.is_dir() {
        return Err(format!("路径是目录，不是文件: {}", path.display()));
    }
    if metadata.len() > MAX_TEXT_BYTES {
        return Err(format!(
            "文件过大（{} 字节），文本工具上限为 {} MB",
            metadata.len(),
            MAX_TEXT_BYTES / 1024 / 1024
        ));
    }
    let bytes =
        fs::read(&path).map_err(|error| format!("读取文件失败 {}: {error}", path.display()))?;
    let decoded = decode_text(&bytes, input.encoding.as_deref().unwrap_or("auto"))?;
    let lines: Vec<&str> = decoded.text.lines().collect();
    let total_lines = lines.len();
    let requested_start = input.start_line.unwrap_or(1).max(1) as usize;
    let start_index = (requested_start - 1).min(total_lines);
    let max_lines = input.max_lines.unwrap_or(400).clamp(1, 5000) as usize;
    let end_index = (start_index + max_lines).min(total_lines);
    let content = lines[start_index..end_index].join("\n");
    Ok(json!({
        "path": path.display().to_string(),
        "encoding": decoded.encoding,
        "lossy": decoded.lossy,
        "bytes": bytes.len(),
        "totalLines": total_lines,
        "startLine": if total_lines == 0 { requested_start } else { start_index + 1 },
        "endLine": end_index,
        "truncated": end_index < total_lines,
        "content": content,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WriteTextArgs {
    path: String,
    content: String,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    create_parents: Option<bool>,
}

fn write_text(args: Value) -> Result<Value, String> {
    let input: WriteTextArgs = parse_args(args)?;
    let path = resolve_local_path(&input.path)?;
    if path.is_dir() {
        return Err(format!("路径是目录，无法写入: {}", path.display()));
    }
    let mode = input
        .mode
        .as_deref()
        .unwrap_or("overwrite")
        .trim()
        .to_ascii_lowercase();
    if !matches!(mode.as_str(), "overwrite" | "append") {
        return Err(format!(
            "不支持的写入模式: {mode}（可选 overwrite / append）"
        ));
    }
    let create_parents = input.create_parents.unwrap_or(true);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        if create_parents {
            fs::create_dir_all(parent)
                .map_err(|error| format!("创建目标目录失败 {}: {error}", parent.display()))?;
        } else {
            return Err(format!("目标目录不存在: {}", parent.display()));
        }
    }
    let existed = path.exists();
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true);
    if mode == "append" {
        options.append(true);
    } else {
        options.truncate(true);
    }
    let mut file = options
        .open(&path)
        .map_err(|error| format!("打开文件失败 {}: {error}", path.display()))?;
    let bytes = input.content.as_bytes();
    file.write_all(bytes)
        .map_err(|error| format!("写入文件失败 {}: {error}", path.display()))?;
    Ok(json!({
        "path": path.display().to_string(),
        "bytesWritten": bytes.len(),
        "mode": mode,
        "existed": existed,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditTextArgs {
    path: String,
    search: String,
    replace: String,
    #[serde(default)]
    replace_all: bool,
    #[serde(default)]
    encoding: Option<String>,
}

fn edit_text(args: Value) -> Result<Value, String> {
    let input: EditTextArgs = parse_args(args)?;
    if input.search.is_empty() {
        return Err("search 不能为空".to_owned());
    }
    let path = resolve_local_path(&input.path)?;
    let metadata =
        fs::metadata(&path).map_err(|error| format!("读取文件失败 {}: {error}", path.display()))?;
    if metadata.is_dir() {
        return Err(format!("路径是目录，不是文件: {}", path.display()));
    }
    if metadata.len() > MAX_TEXT_BYTES {
        return Err(format!(
            "文件过大，文本工具上限为 {} MB",
            MAX_TEXT_BYTES / 1024 / 1024
        ));
    }
    let bytes =
        fs::read(&path).map_err(|error| format!("读取文件失败 {}: {error}", path.display()))?;
    let decoded = decode_text(&bytes, input.encoding.as_deref().unwrap_or("auto"))?;
    let matches = decoded.text.matches(&input.search).count();
    if matches == 0 {
        return Err(format!("未找到要替换的文本（文件 {}）", path.display()));
    }
    if !input.replace_all && matches > 1 {
        return Err(format!(
            "找到 {matches} 处匹配，请提供更精确的 search 文本或设置 replaceAll=true"
        ));
    }
    let updated = if input.replace_all {
        decoded.text.replace(&input.search, &input.replace)
    } else {
        decoded.text.replacen(&input.search, &input.replace, 1)
    };
    let encoded = encode_text(&updated, &decoded.encoding, decoded.had_bom)?;
    fs::write(&path, &encoded)
        .map_err(|error| format!("写入文件失败 {}: {error}", path.display()))?;
    Ok(json!({
        "path": path.display().to_string(),
        "replacements": if input.replace_all { matches } else { 1 },
        "bytesWritten": encoded.len(),
        "encoding": decoded.encoding,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PathPairArgs {
    source: String,
    destination: String,
    #[serde(default)]
    overwrite: bool,
}

fn remove_existing_destination(destination: &Path, overwrite: bool) -> Result<(), String> {
    if !destination.exists() {
        return Ok(());
    }
    if !overwrite {
        return Err(format!(
            "目标路径已存在: {}（如需覆盖请设置 overwrite=true）",
            destination.display()
        ));
    }
    let metadata = fs::symlink_metadata(destination)
        .map_err(|error| format!("读取目标路径失败 {}: {error}", destination.display()))?;
    if metadata.is_dir() {
        fs::remove_dir_all(destination)
            .map_err(|error| format!("删除目标目录失败 {}: {error}", destination.display()))
    } else {
        fs::remove_file(destination)
            .map_err(|error| format!("删除目标文件失败 {}: {error}", destination.display()))
    }
}

fn copy_path(source: &Path, destination: &Path) -> Result<(), String> {
    let metadata = fs::metadata(source)
        .map_err(|error| format!("读取源路径失败 {}: {error}", source.display()))?;
    if metadata.is_dir() {
        fs::create_dir_all(destination)
            .map_err(|error| format!("创建目录失败 {}: {error}", destination.display()))?;
        for entry in fs::read_dir(source)
            .map_err(|error| format!("读取目录失败 {}: {error}", source.display()))?
        {
            let entry = entry.map_err(|error| format!("读取目录项失败: {error}"))?;
            copy_path(&entry.path(), &destination.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if let Some(parent) = destination.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建目标目录失败 {}: {error}", parent.display()))?;
    }
    fs::copy(source, destination).map_err(|error| {
        format!(
            "复制文件失败 {} -> {}: {error}",
            source.display(),
            destination.display()
        )
    })?;
    Ok(())
}

fn copy_file(args: Value) -> Result<Value, String> {
    let input: PathPairArgs = parse_args(args)?;
    let source = resolve_local_path(&input.source)?;
    let destination = resolve_local_path(&input.destination)?;
    if source == destination {
        return Err("源路径与目标路径相同".to_owned());
    }
    if !source.exists() {
        return Err(format!("源路径不存在: {}", source.display()));
    }
    remove_existing_destination(&destination, input.overwrite)?;
    let metadata = fs::metadata(&source)
        .map_err(|error| format!("读取源路径失败 {}: {error}", source.display()))?;
    let kind = if metadata.is_dir() {
        "directory"
    } else {
        "file"
    };
    copy_path(&source, &destination)?;
    Ok(json!({
        "source": source.display().to_string(),
        "destination": destination.display().to_string(),
        "kind": kind,
        "overwrite": input.overwrite,
    }))
}

fn move_file(args: Value) -> Result<Value, String> {
    let input: PathPairArgs = parse_args(args)?;
    let source = resolve_local_path(&input.source)?;
    let destination = resolve_local_path(&input.destination)?;
    if source == destination {
        return Err("源路径与目标路径相同".to_owned());
    }
    if !source.exists() {
        return Err(format!("源路径不存在: {}", source.display()));
    }
    remove_existing_destination(&destination, input.overwrite)?;
    if let Some(parent) = destination.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建目标目录失败 {}: {error}", parent.display()))?;
    }
    let metadata = fs::metadata(&source)
        .map_err(|error| format!("读取源路径失败 {}: {error}", source.display()))?;
    let is_dir = metadata.is_dir();
    if fs::rename(&source, &destination).is_err() {
        copy_path(&source, &destination)?;
        if is_dir {
            fs::remove_dir_all(&source)
                .map_err(|error| format!("删除源目录失败 {}: {error}", source.display()))?;
        } else {
            fs::remove_file(&source)
                .map_err(|error| format!("删除源文件失败 {}: {error}", source.display()))?;
        }
    }
    Ok(json!({
        "source": source.display().to_string(),
        "destination": destination.display().to_string(),
        "kind": if is_dir { "directory" } else { "file" },
        "overwrite": input.overwrite,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeleteArgs {
    path: String,
    #[serde(default)]
    recursive: bool,
}

fn delete_file(args: Value) -> Result<Value, String> {
    let input: DeleteArgs = parse_args(args)?;
    let path = resolve_local_path(&input.path)?;
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| format!("路径不存在或无法访问 {}: {error}", path.display()))?;
    if metadata.is_dir() {
        if !input.recursive {
            return Err(format!(
                "目标是目录: {}。递归删除目录需要设置 recursive=true",
                path.display()
            ));
        }
        fs::remove_dir_all(&path)
            .map_err(|error| format!("删除目录失败 {}: {error}", path.display()))?;
        return Ok(json!({
            "path": path.display().to_string(),
            "kind": "directory",
            "recursive": true,
            "deleted": true,
        }));
    }
    fs::remove_file(&path).map_err(|error| format!("删除文件失败 {}: {error}", path.display()))?;
    Ok(json!({
        "path": path.display().to_string(),
        "kind": "file",
        "recursive": false,
        "deleted": true,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path_string(path: &Path) -> String {
        path.to_string_lossy().to_string()
    }

    #[test]
    fn reads_writes_appends_and_edits_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("notes").join("demo.txt");
        let path = path_string(&file);
        let written = write_text(json!({
            "path": path,
            "content": "line1\nline2\nline3\n",
        }))
        .expect("write");
        assert_eq!(written["mode"], "overwrite");
        assert_eq!(written["bytesWritten"], 18);

        let read = read_text(json!({
            "path": path,
            "startLine": 2,
            "maxLines": 1,
        }))
        .expect("read");
        assert_eq!(read["content"], "line2");
        assert_eq!(read["totalLines"], 3);
        assert_eq!(read["endLine"], 2);
        assert_eq!(read["truncated"], true);

        let edited = edit_text(json!({
            "path": path,
            "search": "line2",
            "replace": "changed",
        }))
        .expect("edit");
        assert_eq!(edited["replacements"], 1);

        write_text(json!({
            "path": path,
            "content": "tail\n",
            "mode": "append",
        }))
        .expect("append");
        let all = read_text(json!({ "path": path })).expect("read all");
        assert_eq!(all["content"], "line1\nchanged\nline3\ntail");
    }

    #[test]
    fn rejects_ambiguous_edit_and_supports_replace_all() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("repeat.txt");
        let path = path_string(&file);
        write_text(json!({
            "path": path,
            "content": "a b a b a",
        }))
        .expect("write");
        let error = edit_text(json!({
            "path": path,
            "search": "a",
            "replace": "x",
        }))
        .expect_err("ambiguous");
        assert!(error.contains("3 处匹配"));
        let edited = edit_text(json!({
            "path": path,
            "search": "a",
            "replace": "x",
            "replaceAll": true,
        }))
        .expect("replace all");
        assert_eq!(edited["replacements"], 3);
        let read = read_text(json!({ "path": path })).expect("read");
        assert_eq!(read["content"], "x b x b x");
    }

    #[test]
    fn copies_moves_and_deletes_files_and_directories() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source_dir = dir.path().join("src");
        fs::create_dir_all(&source_dir).expect("mkdir");
        fs::write(source_dir.join("a.txt"), "hello").expect("write");
        let copy_dir = dir.path().join("copy");
        copy_file(json!({
            "source": path_string(&source_dir),
            "destination": path_string(&copy_dir),
        }))
        .expect("copy");
        assert_eq!(
            fs::read_to_string(copy_dir.join("a.txt")).expect("read"),
            "hello"
        );
        let blocked = copy_file(json!({
            "source": path_string(&source_dir),
            "destination": path_string(&copy_dir),
        }))
        .expect_err("exists");
        assert!(blocked.contains("已存在"));
        copy_file(json!({
            "source": path_string(&source_dir),
            "destination": path_string(&copy_dir),
            "overwrite": true,
        }))
        .expect("overwrite copy");

        let moved = dir.path().join("moved");
        move_file(json!({
            "source": path_string(&copy_dir),
            "destination": path_string(&moved),
        }))
        .expect("move");
        assert!(!copy_dir.exists());
        assert_eq!(
            fs::read_to_string(moved.join("a.txt")).expect("read"),
            "hello"
        );

        let refused = delete_file(json!({ "path": path_string(&moved) })).expect_err("dir guard");
        assert!(refused.contains("recursive=true"));
        delete_file(json!({ "path": path_string(&moved), "recursive": true })).expect("delete");
        assert!(!moved.exists());
    }

    #[test]
    fn detects_gbk_text_automatically() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("gbk.txt");
        let (encoded, _, _) = encoding_rs::GBK.encode("中文内容");
        fs::write(&file, encoded).expect("write bytes");
        let read = read_text(json!({ "path": path_string(&file) })).expect("read");
        assert_eq!(read["content"], "中文内容");
        assert_eq!(read["lossy"], false);
        assert_eq!(read["encoding"], "gb18030");
    }
}
