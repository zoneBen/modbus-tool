//! File and folder comparison plus unified patch creation/application.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use diffy::Patch;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use super::model::{ToolErrorDto, ToolResult};

const MAX_TEXT_BYTES: u64 = 4 * 1024 * 1024;
const PREVIEW_LINES: usize = 400;
const DEFAULT_LIMIT: usize = 80;
const MAX_LIMIT: usize = 5000;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffCompareInput {
    pub left: String,
    pub right: String,
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default)]
    pub offset: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffSummaryDto {
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
    pub same: usize,
    pub binary: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffEntryDto {
    pub path: String,
    pub status: String,
    pub left_size: Option<u64>,
    pub right_size: Option<u64>,
    pub binary: bool,
    pub unified: Option<String>,
    pub added_lines: usize,
    pub removed_lines: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffCompareResultDto {
    pub left: String,
    pub right: String,
    pub is_directory: bool,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
    pub summary: DiffSummaryDto,
    pub entries: Vec<DiffEntryDto>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffPatchCreateInput {
    pub left: String,
    pub right: String,
    pub output_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffPatchCreateResultDto {
    pub path: String,
    pub files: usize,
    pub skipped: Vec<String>,
    pub bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffPatchApplyInput {
    pub target_dir: String,
    pub patch_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffPatchApplyResultDto {
    pub applied: usize,
    pub failed: usize,
    pub files: Vec<String>,
    pub errors: Vec<String>,
}

fn default_limit() -> usize {
    DEFAULT_LIMIT
}

#[derive(Debug, Clone)]
struct ChangedFile {
    path: String,
    status: &'static str,
    left: Option<PathBuf>,
    right: Option<PathBuf>,
    left_size: Option<u64>,
    right_size: Option<u64>,
}

pub fn compare(input: DiffCompareInput) -> ToolResult<DiffCompareResultDto> {
    let left = PathBuf::from(input.left.trim());
    let right = PathBuf::from(input.right.trim());
    if left.as_os_str().is_empty() || right.as_os_str().is_empty() {
        return Err(ToolErrorDto::new(
            "diffPaths",
            "Choose both sides to compare",
        ));
    }
    if !left.exists() || !right.exists() {
        return Err(ToolErrorDto::new(
            "diffPaths",
            "One of the selected paths does not exist",
        ));
    }
    let left_is_dir = left.is_dir();
    let right_is_dir = right.is_dir();
    if left_is_dir != right_is_dir {
        return Err(ToolErrorDto::new(
            "diffPaths",
            "Choose two files or two folders",
        ));
    }

    let mut summary = DiffSummaryDto {
        added: 0,
        removed: 0,
        modified: 0,
        same: 0,
        binary: 0,
    };
    let mut changes = Vec::new();
    if left_is_dir {
        let left_files = walk_files(&left)?;
        let right_files = walk_files(&right)?;
        let mut paths = BTreeSet::new();
        paths.extend(left_files.keys().cloned());
        paths.extend(right_files.keys().cloned());
        for path in paths {
            let left_file = left_files.get(&path).cloned();
            let right_file = right_files.get(&path).cloned();
            let left_size = left_file.as_ref().and_then(|path| file_size(path));
            let right_size = right_file.as_ref().and_then(|path| file_size(path));
            let status = status_of(left_file.as_deref(), right_file.as_deref());
            match status {
                "same" => summary.same += 1,
                "added" => summary.added += 1,
                "removed" => summary.removed += 1,
                _ => summary.modified += 1,
            }
            if status != "same" {
                changes.push(ChangedFile {
                    path,
                    status,
                    left: left_file,
                    right: right_file,
                    left_size,
                    right_size,
                });
            }
        }
    } else {
        let left_size = file_size(&left);
        let right_size = file_size(&right);
        let status = status_of(Some(&left), Some(&right));
        match status {
            "same" => summary.same += 1,
            _ => summary.modified += 1,
        }
        let path = right
            .file_name()
            .or_else(|| left.file_name())
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_owned());
        changes.push(ChangedFile {
            path,
            status,
            left: Some(left.clone()),
            right: Some(right.clone()),
            left_size,
            right_size,
        });
    }

    changes.sort_by(|a, b| a.path.cmp(&b.path));
    let total = changes.len();
    let limit = input.limit.clamp(1, MAX_LIMIT);
    let offset = input.offset.min(total);
    let slice = &changes[offset..(offset + limit).min(total)];
    let mut entries = Vec::with_capacity(slice.len());
    for change in slice {
        let preview = preview_for(change);
        if preview.as_ref().is_some_and(|value| value.binary) {
            summary.binary += 1;
        }
        entries.push(DiffEntryDto {
            path: change.path.clone(),
            status: change.status.to_owned(),
            left_size: change.left_size,
            right_size: change.right_size,
            binary: preview.as_ref().is_some_and(|value| value.binary),
            unified: preview.as_ref().and_then(|value| value.unified.clone()),
            added_lines: preview.as_ref().map(|value| value.added).unwrap_or(0),
            removed_lines: preview.as_ref().map(|value| value.removed).unwrap_or(0),
        });
    }

    Ok(DiffCompareResultDto {
        left: left.to_string_lossy().into_owned(),
        right: right.to_string_lossy().into_owned(),
        is_directory: left_is_dir,
        total,
        offset,
        limit,
        has_more: offset + entries.len() < total,
        summary,
        entries,
    })
}

struct Preview {
    binary: bool,
    unified: Option<String>,
    added: usize,
    removed: usize,
}

fn preview_for(change: &ChangedFile) -> Option<Preview> {
    let (Some(old), Some(new)) = (
        text_or_empty(change.left.as_deref()),
        text_or_empty(change.right.as_deref()),
    ) else {
        return Some(Preview {
            binary: true,
            unified: None,
            added: 0,
            removed: 0,
        });
    };
    let raw = diffy::create_patch(&old, &new).to_string();
    let body = raw.lines().skip(2).collect::<Vec<_>>().join(
        "
",
    );
    let patch = format!(
        "--- a/{}
+++ b/{}
{body}",
        change.path, change.path
    );
    let mut lines = Vec::new();
    let mut added = 0usize;
    let mut removed = 0usize;
    for line in patch.lines() {
        if line.starts_with('+') && !line.starts_with("+++") {
            added += 1;
        } else if line.starts_with('-') && !line.starts_with("---") {
            removed += 1;
        }
        if lines.len() < PREVIEW_LINES {
            lines.push(line);
        }
    }
    let suffix = if patch.lines().count() > PREVIEW_LINES {
        format!(
            "\n... ({} more lines)",
            patch.lines().count() - PREVIEW_LINES
        )
    } else {
        String::new()
    };
    Some(Preview {
        binary: false,
        unified: Some(format!("{}{suffix}", lines.join("\n"))),
        added,
        removed,
    })
}

/// Missing sides are treated as empty text; `None` means binary or unreadable.
fn text_or_empty(path: Option<&Path>) -> Option<String> {
    let Some(path) = path else {
        return Some(String::new());
    };
    if path.metadata().map(|meta| meta.len()).unwrap_or(0) > MAX_TEXT_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn status_of(left: Option<&Path>, right: Option<&Path>) -> &'static str {
    match (left, right) {
        (Some(left), Some(right)) => {
            let left_size = file_size(left);
            let right_size = file_size(right);
            if left_size.is_some() && left_size == right_size && same_hash(left, right) {
                "same"
            } else {
                "modified"
            }
        }
        (Some(_), None) => "removed",
        (None, Some(_)) => "added",
        (None, None) => "same",
    }
}

fn same_hash(left: &Path, right: &Path) -> bool {
    match (hash_file(left), hash_file(right)) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

fn hash_file(path: &Path) -> Option<[u8; 32]> {
    let bytes = fs::read(path).ok()?;
    Some(Sha256::digest(&bytes).into())
}

fn file_size(path: &Path) -> Option<u64> {
    path.metadata().ok().map(|meta| meta.len())
}

fn walk_files(root: &Path) -> ToolResult<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    let walker = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            !matches!(
                entry.file_name().to_string_lossy().as_ref(),
                ".git" | ".svn" | ".hg" | "node_modules" | "target"
            )
        });
    for entry in walker {
        let entry = entry.map_err(|error| ToolErrorDto::new("diffWalk", error.to_string()))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(root)
            .map_err(|error| ToolErrorDto::new("diffWalk", error.to_string()))?;
        files.insert(
            relative.to_string_lossy().replace('\\', "/"),
            entry.path().to_owned(),
        );
    }
    Ok(files)
}

pub fn create_patch(input: DiffPatchCreateInput) -> ToolResult<DiffPatchCreateResultDto> {
    let left = PathBuf::from(input.left.trim());
    let right = PathBuf::from(input.right.trim());
    if !left.exists() || !right.exists() {
        return Err(ToolErrorDto::new(
            "diffPaths",
            "One of the selected paths does not exist",
        ));
    }
    let mut sections = Vec::new();
    let mut skipped = Vec::new();
    let left_is_dir = left.is_dir();
    let right_is_dir = right.is_dir();
    if left_is_dir != right_is_dir {
        return Err(ToolErrorDto::new(
            "diffPaths",
            "Choose two files or two folders",
        ));
    }
    if left_is_dir {
        let left_files = walk_files(&left)?;
        let right_files = walk_files(&right)?;
        let mut paths = BTreeSet::new();
        paths.extend(left_files.keys().cloned());
        paths.extend(right_files.keys().cloned());
        for path in paths {
            let left_file = left_files.get(&path).cloned();
            let right_file = right_files.get(&path).cloned();
            if status_of(left_file.as_deref(), right_file.as_deref()) == "same" {
                continue;
            }
            match patch_section(&path, left_file.as_deref(), right_file.as_deref()) {
                Ok(Some(section)) => sections.push(section),
                Ok(None) => skipped.push(path),
                Err(error) => skipped.push(format!("{path}: {}", error.detail)),
            }
        }
    } else {
        let path = right
            .file_name()
            .or_else(|| left.file_name())
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_owned());
        match patch_section(&path, Some(&left), Some(&right))? {
            Some(section) => sections.push(section),
            None => skipped.push(path),
        }
    }
    if sections.is_empty() {
        return Err(ToolErrorDto::new(
            "diffNoChanges",
            "No text changes were found to include in the patch",
        ));
    }
    let output = PathBuf::from(input.output_path.trim());
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|error| ToolErrorDto::new("diffPatch", error.to_string()))?;
    }
    let contents = sections.join("\n");
    fs::write(&output, &contents)
        .map_err(|error| ToolErrorDto::new("diffPatch", error.to_string()))?;
    Ok(DiffPatchCreateResultDto {
        path: output.to_string_lossy().into_owned(),
        files: sections.len(),
        skipped,
        bytes: contents.len() as u64,
    })
}

fn patch_section(
    path: &str,
    left: Option<&Path>,
    right: Option<&Path>,
) -> ToolResult<Option<String>> {
    let (Some(old), Some(new)) = (text_or_empty(left), text_or_empty(right)) else {
        return Ok(None);
    };
    if old == new {
        return Ok(None);
    }
    let patch = diffy::create_patch(&old, &new).to_string();
    let Some((_, hunks)) = patch.split_once('\n') else {
        return Ok(None);
    };
    let Some((_, hunks)) = hunks.split_once('\n') else {
        return Ok(None);
    };
    let old_header = if left.is_some() {
        format!("a/{path}")
    } else {
        "/dev/null".to_owned()
    };
    let new_header = if right.is_some() {
        format!("b/{path}")
    } else {
        "/dev/null".to_owned()
    };
    Ok(Some(format!("--- {old_header}\n+++ {new_header}\n{hunks}")))
}

pub fn apply_patch(input: DiffPatchApplyInput) -> ToolResult<DiffPatchApplyResultDto> {
    let target = PathBuf::from(input.target_dir.trim());
    if !target.is_dir() {
        return Err(ToolErrorDto::new(
            "diffTarget",
            "Choose an existing target folder",
        ));
    }
    let patch_text = fs::read_to_string(input.patch_path.trim())
        .map_err(|error| ToolErrorDto::new("diffPatch", error.to_string()))?;
    let sections = split_patch(&patch_text);
    if sections.is_empty() {
        return Err(ToolErrorDto::new("diffPatch", "The patch file is empty"));
    }
    let mut applied = 0usize;
    let mut failed = 0usize;
    let mut files = Vec::new();
    let mut errors = Vec::new();
    for section in sections {
        match apply_section(&target, &section) {
            Ok(path) => {
                applied += 1;
                files.push(path);
            }
            Err(error) => {
                failed += 1;
                errors.push(format!("{}: {}", error.code, error.detail));
            }
        }
    }
    Ok(DiffPatchApplyResultDto {
        applied,
        failed,
        files,
        errors,
    })
}

fn split_patch(text: &str) -> Vec<String> {
    let mut starts = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        if line.starts_with("--- ")
            && lines
                .get(index + 1)
                .is_some_and(|next| next.starts_with("+++ "))
        {
            starts.push(index);
        }
    }
    let mut sections = Vec::new();
    for (position, start) in starts.iter().enumerate() {
        let mut end = starts.get(position + 1).copied().unwrap_or(lines.len());
        while end > *start && lines[end - 1].trim().is_empty() {
            end -= 1;
        }
        let mut section = lines[*start..end].join("\n");
        section.push('\n');
        sections.push(section);
    }
    sections
}

fn apply_section(target: &Path, section: &str) -> ToolResult<String> {
    let mut lines = section.lines();
    let old_line = lines
        .next()
        .ok_or_else(|| ToolErrorDto::new("diffPatch", "Malformed patch section"))?;
    let new_line = lines
        .next()
        .ok_or_else(|| ToolErrorDto::new("diffPatch", "Malformed patch section"))?;
    if !old_line.starts_with("--- ") || !new_line.starts_with("+++ ") {
        return Err(ToolErrorDto::new("diffPatch", "Malformed patch headers"));
    }
    let old_raw = old_line["--- ".len()..]
        .split('\t')
        .next()
        .unwrap_or_default()
        .trim();
    let new_raw = new_line["+++ ".len()..]
        .split('\t')
        .next()
        .unwrap_or_default()
        .trim();
    if old_raw == "/dev/null" && new_raw == "/dev/null" {
        return Err(ToolErrorDto::new("diffPatch", "Invalid patch section"));
    }
    let relative = if new_raw != "/dev/null" {
        safe_relative(new_raw.strip_prefix("b/").unwrap_or(new_raw))?
    } else {
        safe_relative(old_raw.strip_prefix("a/").unwrap_or(old_raw))?
    };
    let path = target.join(&relative);
    let display = relative.to_string_lossy().replace('\\', "/");
    if new_raw == "/dev/null" {
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|error| ToolErrorDto::new("diffPatch", error.to_string()))?;
        }
        return Ok(display);
    }
    let base = if old_raw == "/dev/null" {
        String::new()
    } else {
        fs::read_to_string(&path)
            .map_err(|error| ToolErrorDto::new("diffPatch", error.to_string()))?
    };
    let patch = Patch::from_str(section)
        .map_err(|error| ToolErrorDto::new("diffPatch", format!("{display}: {error}")))?;
    let updated = diffy::apply(&base, &patch)
        .map_err(|error| ToolErrorDto::new("diffPatch", error.to_string()))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| ToolErrorDto::new("diffPatch", error.to_string()))?;
    }
    fs::write(&path, updated).map_err(|error| ToolErrorDto::new("diffPatch", error.to_string()))?;
    Ok(display)
}

fn safe_relative(path: &str) -> ToolResult<PathBuf> {
    let path = path.trim();
    if path.is_empty() || path == "/dev/null" {
        return Err(ToolErrorDto::new("diffPatchPath", "Invalid patch path"));
    }
    let candidate = Path::new(path);
    if candidate.is_absolute() {
        return Err(ToolErrorDto::new(
            "diffPatchPath",
            "Patch contains an absolute path",
        ));
    }
    let mut output = PathBuf::new();
    for component in candidate.components() {
        match component {
            Component::Normal(value) => output.push(value),
            _ => {
                return Err(ToolErrorDto::new(
                    "diffPatchPath",
                    "Patch contains an unsafe path",
                ));
            }
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(path, contents).expect("write");
    }

    fn copy_tree(from: &Path, to: &Path) {
        for entry in WalkDir::new(from) {
            let entry = entry.expect("walk");
            let relative = entry.path().strip_prefix(from).expect("strip");
            let target = to.join(relative);
            if entry.file_type().is_dir() {
                fs::create_dir_all(&target).expect("mkdir");
            } else {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).expect("mkdir");
                }
                fs::copy(entry.path(), &target).expect("copy");
            }
        }
    }

    #[test]
    fn compares_folders_and_round_trips_a_patch() {
        let temp = tempfile::tempdir().expect("tempdir");
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        let target = temp.path().join("target");
        write(&left.join("a.txt"), "one\ntwo\n");
        write(&right.join("a.txt"), "one\nTWO\n");
        write(&left.join("gone.txt"), "removed\n");
        write(&right.join("new.txt"), "added\n");

        let compared = compare(DiffCompareInput {
            left: left.to_string_lossy().into_owned(),
            right: right.to_string_lossy().into_owned(),
            limit: 50,
            offset: 0,
        })
        .expect("compare");
        assert_eq!(compared.total, 3);
        assert_eq!(compared.summary.added, 1);
        assert_eq!(compared.summary.removed, 1);
        assert_eq!(compared.summary.modified, 1);
        assert!(!compared.has_more);

        let patch_path = temp.path().join("changes.patch");
        let created = create_patch(DiffPatchCreateInput {
            left: left.to_string_lossy().into_owned(),
            right: right.to_string_lossy().into_owned(),
            output_path: patch_path.to_string_lossy().into_owned(),
        })
        .expect("create patch");
        assert_eq!(created.files, 3);

        copy_tree(&left, &target);
        let applied = apply_patch(DiffPatchApplyInput {
            target_dir: target.to_string_lossy().into_owned(),
            patch_path: patch_path.to_string_lossy().into_owned(),
        })
        .expect("apply patch");
        assert_eq!(applied.failed, 0, "{:?}", applied.errors);
        assert_eq!(applied.applied, 3);
        assert_eq!(
            fs::read_to_string(target.join("a.txt")).unwrap(),
            "one\nTWO\n"
        );
        assert_eq!(
            fs::read_to_string(target.join("new.txt")).unwrap(),
            "added\n"
        );
        assert!(!target.join("gone.txt").exists());
    }

    #[test]
    fn parses_generated_hunk() {
        let section = "--- a/a.txt
+++ b/a.txt
@@ -1,2 +1,2 @@
 one
-two
+TWO
";
        eprintln!("{:?}", Patch::from_str(section));
        assert!(Patch::from_str(section).is_ok());
    }

    #[test]
    fn rejects_unsafe_patch_paths() {
        assert!(safe_relative("a/../../escape.txt").is_err());
        assert!(safe_relative("C:/absolute.txt").is_err());
        assert!(safe_relative("folder/file.txt").is_ok());
    }
}
