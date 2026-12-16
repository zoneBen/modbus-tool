use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};

use super::model::{
    CommandDto, PackageInfoDto, PackageSourceDto, ParamDto, TaskGroupDto, TaskVersionDto,
};
use super::storage::safe_segment;
use crate::tools::model::{ToolErrorDto, ToolResult};

const AUTHORED_MARKER: &str = ".authored";

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct FileInfo {
    #[serde(default)]
    id: String,
    #[serde(default)]
    task_code: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    download_url: String,
    #[serde(default)]
    task_type: String,
    #[serde(default)]
    version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct FileParam {
    #[serde(default)]
    name: String,
    #[serde(default)]
    code: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(rename = "enum", default, skip_serializing_if = "Option::is_none")]
    enum_values: Option<String>,
    #[serde(default)]
    default: serde_json::Value,
    #[serde(default)]
    required: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct FileCommand {
    #[serde(default)]
    name: String,
    #[serde(default)]
    task_file: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default)]
    params: Vec<FileParam>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct FilePackage {
    #[serde(default)]
    info: FileInfo,
    #[serde(default)]
    commands: Vec<FileCommand>,
}

impl FilePackage {
    fn from_source(source: &PackageSourceDto) -> Self {
        Self {
            info: FileInfo {
                id: if source.info.id.is_empty() {
                    source.info.task_code.clone()
                } else {
                    source.info.id.clone()
                },
                task_code: source.info.task_code.clone(),
                name: source.info.name.clone(),
                author: source.info.author.clone(),
                download_url: source.info.download_url.clone(),
                task_type: source.info.task_type.clone(),
                version: if source.info.version.is_empty() {
                    source.version.clone()
                } else {
                    source.info.version.clone()
                },
                description: source.info.description.clone(),
            },
            commands: source
                .commands
                .iter()
                .map(|command| FileCommand {
                    name: command.name.clone(),
                    task_file: command.task_file.clone(),
                    description: command.description.clone(),
                    params: command
                        .params
                        .iter()
                        .map(|param| FileParam {
                            name: param.name.clone(),
                            code: param.code.clone(),
                            kind: param.kind.clone(),
                            enum_values: param.enum_values.clone(),
                            default: param.default.clone(),
                            required: param.required,
                            description: param.description.clone(),
                            min: param.min,
                            max: param.max,
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    fn to_source(&self, files: BTreeMap<String, String>, info_text: String) -> PackageSourceDto {
        PackageSourceDto {
            info: PackageInfoDto {
                id: self.info.id.clone(),
                task_code: self.info.task_code.clone(),
                name: self.info.name.clone(),
                author: self.info.author.clone(),
                download_url: self.info.download_url.clone(),
                task_type: self.info.task_type.clone(),
                version: self.info.version.clone(),
                description: self.info.description.clone(),
            },
            commands: self
                .commands
                .iter()
                .map(|command| CommandDto {
                    name: command.name.clone(),
                    task_file: command.task_file.clone(),
                    description: command.description.clone(),
                    params: command
                        .params
                        .iter()
                        .map(|param| ParamDto {
                            name: param.name.clone(),
                            code: param.code.clone(),
                            kind: param.kind.clone(),
                            enum_values: param.enum_values.clone(),
                            default: param.default.clone(),
                            required: param.required,
                            description: param.description.clone(),
                            min: param.min,
                            max: param.max,
                        })
                        .collect(),
                })
                .collect(),
            files,
            info_text,
            version: self.info.version.clone(),
            base_task_code: None,
            base_md5: None,
        }
    }
}

fn read_package_file(dir: &Path) -> ToolResult<FilePackage> {
    let path = dir.join("package.json");
    let text = fs::read_to_string(&path).map_err(|error| {
        ToolErrorDto::new("packageRead", format!("读取 package.json 失败: {error}"))
    })?;
    serde_json::from_str(&text).map_err(|error| {
        ToolErrorDto::new("packageParse", format!("解析 package.json 失败: {error}"))
    })
}

/// Read package metadata and editable source files for the visual builder.
pub fn read_package_source(dir: &Path) -> ToolResult<PackageSourceDto> {
    let package = read_package_file(dir)?;
    let mut files = BTreeMap::new();
    let entries =
        fs::read_dir(dir).map_err(|error| ToolErrorDto::new("packageRead", error.to_string()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if matches!(
            name,
            "package.json" | "info.txt" | "version.txt" | "task.zip" | AUTHORED_MARKER
        ) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.len() > 2 * 1024 * 1024 {
            continue;
        }
        if let Ok(bytes) = fs::read(&path)
            && let Ok(text) = String::from_utf8(bytes)
        {
            files.insert(name.to_owned(), text);
        }
    }
    let info_text = fs::read_to_string(dir.join("info.txt")).unwrap_or_default();
    Ok(package.to_source(files, info_text))
}

fn validate_file_name(name: &str) -> ToolResult<()> {
    if name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || name.contains(':')
    {
        return Err(ToolErrorDto::new(
            "invalidFileName",
            format!("非法文件名: {name}"),
        ));
    }
    Ok(())
}

fn normalized_package_version(source: &PackageSourceDto) -> String {
    if source.version.trim().is_empty() {
        if source.info.version.trim().is_empty() {
            "v1.0".to_owned()
        } else {
            source.info.version.trim().to_owned()
        }
    } else {
        source.version.trim().to_owned()
    }
}

pub fn write_package_source(dir: &Path, source: &PackageSourceDto) -> ToolResult<()> {
    fs::create_dir_all(dir)
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
    let package = FilePackage::from_source(source);
    let json = serde_json::to_string_pretty(&package)
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
    fs::write(dir.join("package.json"), json)
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
    let info_text = if source.info_text.trim().is_empty() {
        source.info.description.clone()
    } else {
        source.info_text.clone()
    };
    fs::write(dir.join("info.txt"), info_text)
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
    let version = normalized_package_version(source);
    fs::write(dir.join("version.txt"), version)
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
    for (name, content) in &source.files {
        validate_file_name(name)?;
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
        }
        fs::write(path, content)
            .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
    }
    Ok(())
}

/// Validate and save an authored task package. Returns `(task_code, md5, version, name)`.
pub fn save_authored_package(
    tasks_dir: &Path,
    source: &PackageSourceDto,
) -> ToolResult<(String, String, String, String)> {
    let task_code = source.info.task_code.trim();
    if !safe_segment(task_code) {
        return Err(ToolErrorDto::new(
            "validationFailed",
            "task_code 只能包含字母、数字、点、下划线和短横线",
        ));
    }
    if source.info.name.trim().is_empty() {
        return Err(ToolErrorDto::new("validationFailed", "任务名称不能为空"));
    }
    if source.commands.is_empty() {
        return Err(ToolErrorDto::new(
            "validationFailed",
            "至少需要一个命令（commands）",
        ));
    }
    let mut seen_files = BTreeSet::new();
    for command in &source.commands {
        if command.name.trim().is_empty() {
            return Err(ToolErrorDto::new("validationFailed", "命令名称不能为空"));
        }
        if !safe_segment(&command.task_file)
            || !(command.task_file.ends_with(".yaml") || command.task_file.ends_with(".yml"))
        {
            return Err(ToolErrorDto::new(
                "validationFailed",
                format!(
                    "命令 {} 的 task_file 必须是当前目录下的 .yaml/.yml 文件名",
                    command.name
                ),
            ));
        }
        if !seen_files.insert(command.task_file.clone()) {
            return Err(ToolErrorDto::new(
                "validationFailed",
                format!("task_file 重复: {}", command.task_file),
            ));
        }
        let Some(yaml) = source.files.get(&command.task_file) else {
            return Err(ToolErrorDto::new(
                "validationFailed",
                format!("缺少任务脚本文件: {}", command.task_file),
            ));
        };
        ssh_automation::TaskFile::load_from_str(yaml).map_err(|error| {
            ToolErrorDto::new(
                "validationFailed",
                format!("{} 校验失败: {error}", command.task_file),
            )
        })?;
        for param in &command.params {
            if !ssh_automation::validate::is_valid_ident(&param.code) {
                return Err(ToolErrorDto::new(
                    "validationFailed",
                    format!("参数 code {:?} 不是合法标识符", param.code),
                ));
            }
        }
    }
    for name in source.files.keys() {
        validate_file_name(name)?;
    }

    // Authored local packages use a deterministic directory id derived from
    // task_code + version instead of a content hash. Re-saving edits keeps the
    // same local path, so files copied into the package directory (installers,
    // attachments, subdirectories) are preserved in place.
    let version = normalized_package_version(source);
    let hash_input = format!("{task_code}\0{version}");
    let md5 = hex::encode(Md5::digest(hash_input.as_bytes()));
    let dest = tasks_dir.join(task_code).join(&md5);
    fs::create_dir_all(&dest)
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;

    // Copy non-package extras from a base package and from any previously
    // authored version before removing stale authored directories.
    let mut extra_sources: Vec<PathBuf> = Vec::new();
    if let (Some(base_code), Some(base_md5)) = (&source.base_task_code, &source.base_md5)
        && safe_segment(base_code)
        && safe_segment(base_md5)
    {
        let base_dir = tasks_dir.join(base_code).join(base_md5);
        if base_dir.exists() && base_dir != dest {
            extra_sources.push(base_dir);
        }
    }
    let mut stale_authored: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(tasks_dir.join(task_code)) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() || path == dest || !path.join(AUTHORED_MARKER).exists() {
                continue;
            }
            if !extra_sources.contains(&path) {
                extra_sources.push(path.clone());
            }
            stale_authored.push(path);
        }
    }
    for source_dir in &extra_sources {
        copy_extra_files(source_dir, &dest)?;
    }
    for path in stale_authored {
        let _ = fs::remove_dir_all(&path);
    }
    write_package_source(&dest, source)?;
    fs::write(dest.join(AUTHORED_MARKER), b"1")
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
    let version = fs::read_to_string(dest.join("version.txt"))
        .unwrap_or_default()
        .trim()
        .to_owned();
    Ok((task_code.to_owned(), md5, version, source.info.name.clone()))
}

pub fn delete_local_version(tasks_dir: &Path, task_code: &str, md5: &str) -> ToolResult<()> {
    if !safe_segment(task_code) || !safe_segment(md5) {
        return Err(ToolErrorDto::new("invalidPath", "非法任务路径"));
    }
    let dir = tasks_dir.join(task_code).join(md5);
    if !dir.exists() {
        return Err(ToolErrorDto::new("notFound", "任务版本不存在"));
    }
    fs::remove_dir_all(&dir)
        .map_err(|error| ToolErrorDto::new("packageDelete", error.to_string()))?;
    Ok(())
}

/// Read a local version's package.json and metadata for listing.
pub fn local_task_version(tasks_dir: &Path) -> ToolResult<Vec<(TaskVersionDto, PathBuf)>> {
    let mut result = Vec::new();
    let Ok(task_code_dirs) = fs::read_dir(tasks_dir) else {
        return Ok(result);
    };
    for task_code_entry in task_code_dirs.flatten() {
        if !task_code_entry.path().is_dir() {
            continue;
        }
        let task_code = task_code_entry.file_name().to_string_lossy().to_string();
        let Ok(version_dirs) = fs::read_dir(task_code_entry.path()) else {
            continue;
        };
        for version_entry in version_dirs.flatten() {
            if !version_entry.path().is_dir() {
                continue;
            }
            let md5 = version_entry.file_name().to_string_lossy().to_string();
            let dir = version_entry.path();
            let version_file = dir.join("version.txt");
            if !version_file.exists() || !dir.join("package.json").exists() {
                continue;
            }
            let local_version = fs::read_to_string(&version_file)
                .unwrap_or_default()
                .trim()
                .to_owned();
            let package = match read_package_file(&dir) {
                Ok(package) => package,
                Err(_) => continue,
            };
            let info_text = fs::read_to_string(dir.join("info.txt")).unwrap_or_default();
            let name = if package.info.name.is_empty() {
                let info_name = info_text
                    .lines()
                    .find_map(|line| line.trim().strip_prefix("name:").map(str::trim))
                    .filter(|value| !value.is_empty());
                info_name
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("本地任务 ({})", &md5[..6.min(md5.len())]))
            } else {
                package.info.name.clone()
            };
            let author = if package.info.author.is_empty() {
                "local".to_owned()
            } else {
                package.info.author.clone()
            };
            let task_type = if package.info.task_type.is_empty() {
                "custom".to_owned()
            } else {
                package.info.task_type.clone()
            };
            result.push((
                TaskVersionDto {
                    id: format!("local-{}", &md5[..8.min(md5.len())]),
                    task_code: task_code.clone(),
                    name,
                    author,
                    download_url: String::new(),
                    task_type,
                    md5: md5.clone(),
                    created_at: super::storage::now_ms() / 1000,
                    version: local_version.clone(),
                    status: "local_only".to_owned(),
                    local_path: dir.to_string_lossy().to_string(),
                    local_version: local_version.clone(),
                    remote_version: String::new(),
                },
                dir,
            ));
        }
    }
    Ok(result)
}

pub fn merge_task_groups(
    tasks_dir: &Path,
    online: &[super::model::OnlineTaskDto],
) -> ToolResult<Vec<TaskGroupDto>> {
    let mut groups: BTreeMap<String, TaskGroupDto> = BTreeMap::new();
    let online_codes_md5: BTreeSet<(String, String)> = online
        .iter()
        .map(|task| (task.task_code.clone(), task.md5.clone()))
        .collect();

    for task in online {
        let group = groups
            .entry(task.task_code.clone())
            .or_insert_with(|| TaskGroupDto {
                task_code: task.task_code.clone(),
                name: task.name.clone(),
                versions: Vec::new(),
            });
        let local_version = fs::read_to_string(
            tasks_dir
                .join(&task.task_code)
                .join(&task.md5)
                .join("version.txt"),
        )
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
        let status = match &local_version {
            None => "not_downloaded",
            Some(local) if local == &task.version => "downloaded",
            Some(_) => "upgradable",
        };
        group.versions.push(TaskVersionDto {
            id: task.id.clone(),
            task_code: task.task_code.clone(),
            name: task.name.clone(),
            author: task.author.clone(),
            download_url: task.download_url.clone(),
            task_type: task.task_type.clone(),
            md5: task.md5.clone(),
            created_at: task.created_at,
            version: task.version.clone(),
            status: status.to_owned(),
            local_path: String::new(),
            local_version: local_version.unwrap_or_default(),
            remote_version: task.version.clone(),
        });
    }

    for (mut version, dir) in local_task_version(tasks_dir)? {
        if online_codes_md5.contains(&(version.task_code.clone(), version.md5.clone())) {
            continue;
        }
        let entry = groups
            .entry(version.task_code.clone())
            .or_insert_with(|| TaskGroupDto {
                task_code: version.task_code.clone(),
                name: version.name.clone(),
                versions: Vec::new(),
            });
        version.local_path = dir.to_string_lossy().to_string();
        entry.versions.push(version);
    }

    let mut groups: Vec<TaskGroupDto> = groups.into_values().collect();
    for group in &mut groups {
        group.versions.sort_by(|left, right| {
            right
                .created_at
                .cmp(&left.created_at)
                .then_with(|| left.name.cmp(&right.name))
        });
    }
    groups.sort_by(|left, right| left.task_code.cmp(&right.task_code));
    Ok(groups)
}

fn common_root_prefix(names: &[String]) -> Option<String> {
    let first = names.first()?;
    let prefix = first.split('/').next()?.to_owned();
    if prefix.is_empty()
        || names
            .iter()
            .any(|name| !name.starts_with(&format!("{prefix}/")))
    {
        return None;
    }
    Some(prefix)
}

fn extract_zip_bytes(bytes: &[u8], dest: &Path) -> ToolResult<()> {
    let reader = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|error| ToolErrorDto::new("zipInvalid", error.to_string()))?;
    let names: Vec<String> = (0..archive.len())
        .filter_map(|index| {
            let file = archive.by_index(index).ok()?;
            let name = file.name().ok()?;
            Some(name.into_owned())
        })
        .collect();
    let strip_root = if names.iter().any(|name| name == "package.json") {
        None
    } else {
        common_root_prefix(&names)
    };
    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|error| ToolErrorDto::new("zipInvalid", error.to_string()))?;
        let Some(enclosed) = file.enclosed_name() else {
            return Err(ToolErrorDto::new("zipInvalid", "压缩包包含非法路径"));
        };
        let relative: PathBuf = if let Some(root) = &strip_root {
            enclosed
                .strip_prefix(root)
                .map(Path::to_path_buf)
                .map_err(|_| ToolErrorDto::new("zipInvalid", "压缩包目录结构异常"))?
        } else {
            enclosed
        };
        if relative.as_os_str().is_empty() {
            continue;
        }
        let target = dest.join(&relative);
        if file.is_dir() {
            fs::create_dir_all(&target)
                .map_err(|error| ToolErrorDto::new("zipExtract", error.to_string()))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| ToolErrorDto::new("zipExtract", error.to_string()))?;
        }
        let mut output = fs::File::create(&target)
            .map_err(|error| ToolErrorDto::new("zipExtract", error.to_string()))?;
        std::io::copy(&mut file, &mut output)
            .map_err(|error| ToolErrorDto::new("zipExtract", error.to_string()))?;
    }
    Ok(())
}

/// Import a task zip from disk into `tasks/{task_code}/{md5}`.
pub fn import_zip(
    tasks_dir: &Path,
    zip_path: &Path,
    expect_md5: Option<&str>,
) -> ToolResult<(String, String, String, String)> {
    let bytes = fs::read(zip_path)
        .map_err(|error| ToolErrorDto::new("zipRead", format!("读取压缩包失败: {error}")))?;
    import_zip_bytes(tasks_dir, &bytes, expect_md5)
}

pub fn import_zip_bytes(
    tasks_dir: &Path,
    bytes: &[u8],
    expect_md5: Option<&str>,
) -> ToolResult<(String, String, String, String)> {
    let md5 = hex::encode(Md5::digest(bytes));
    if let Some(expected) = expect_md5
        && !expected.is_empty()
        && !md5.eq_ignore_ascii_case(expected)
    {
        return Err(ToolErrorDto::new(
            "md5Mismatch",
            format!("任务包 MD5 校验失败（期望 {expected}，实际 {md5}）"),
        ));
    }
    let temp = tempfile::Builder::new()
        .prefix("automation-import-")
        .tempdir()
        .map_err(|error| ToolErrorDto::new("zipExtract", error.to_string()))?;
    extract_zip_bytes(bytes, temp.path())?;
    let package = read_package_file(temp.path())?;
    let task_code = package.info.task_code.trim().to_owned();
    if !safe_segment(&task_code) {
        return Err(ToolErrorDto::new(
            "packageInvalid",
            "package.json 中的 task_code 非法",
        ));
    }
    let dest = tasks_dir.join(&task_code).join(&md5);
    if dest.exists() {
        return Err(ToolErrorDto::new("alreadyExists", "该任务版本已存在"));
    }
    fs::create_dir_all(dest.parent().unwrap_or(tasks_dir))
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
    copy_dir(temp.path(), &dest)?;
    if !dest.join("version.txt").exists() {
        let version = if package.info.version.trim().is_empty() {
            "unknown"
        } else {
            package.info.version.trim()
        };
        fs::write(dest.join("version.txt"), version)
            .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
    }
    let version = fs::read_to_string(dest.join("version.txt"))
        .unwrap_or_default()
        .trim()
        .to_owned();
    Ok((task_code, md5, version, package.info.name.clone()))
}

fn copy_extra_files(source: &Path, dest: &Path) -> ToolResult<()> {
    for entry in fs::read_dir(source)
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            "package.json" | "info.txt" | "version.txt" | AUTHORED_MARKER | "task.zip"
        ) {
            continue;
        }
        let path = entry.path();
        let target = dest.join(&name);
        if path.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            fs::copy(&path, &target)
                .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
        }
    }
    Ok(())
}

fn copy_dir(source: &Path, dest: &Path) -> ToolResult<()> {
    fs::create_dir_all(dest)
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
    for entry in fs::read_dir(source)
        .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?
        .flatten()
    {
        let path = entry.path();
        let target = dest.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            fs::copy(&path, &target)
                .map_err(|error| ToolErrorDto::new("packageWrite", error.to_string()))?;
        }
    }
    Ok(())
}

/// Write the contents of `dir` into a zip archive at `zip_path`.
pub fn export_zip(dir: &Path, zip_path: &Path) -> ToolResult<()> {
    let file = fs::File::create(zip_path)
        .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    write_zip_dir(&mut writer, dir, dir, options)?;
    writer
        .finish()
        .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
    Ok(())
}

fn write_zip_dir(
    writer: &mut zip::ZipWriter<fs::File>,
    base: &Path,
    dir: &Path,
    options: zip::write::SimpleFileOptions,
) -> ToolResult<()> {
    for entry in fs::read_dir(dir)
        .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?
        .flatten()
    {
        let path = entry.path();
        let name = path
            .strip_prefix(base)
            .map_err(|_| ToolErrorDto::new("zipWrite", "路径错误"))?
            .to_string_lossy()
            .replace('\\', "/");
        if name == AUTHORED_MARKER || name == "task.zip" {
            continue;
        }
        if path.is_dir() {
            writer
                .add_directory(format!("{name}/"), options)
                .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
            write_zip_dir(writer, base, &path, options)?;
        } else {
            writer
                .start_file(name, options)
                .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
            let mut file = fs::File::open(&path)
                .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
            let mut buffer = Vec::new();
            file.read_to_end(&mut buffer)
                .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
            writer
                .write_all(&buffer)
                .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
        }
    }
    Ok(())
}

pub fn validate_yaml(yaml: &str) -> ToolResult<()> {
    ssh_automation::TaskFile::load_from_str(yaml)
        .map(|_| ())
        .map_err(|error| ToolErrorDto::new("taskInvalid", error.to_string()))
}
