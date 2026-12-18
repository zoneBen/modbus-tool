//! Built-in and external skills/documents that the assistant can read on
//! demand to avoid guessing complex schemas and wasting tokens on repeated
//! validation errors.
//!
//! Built-in skill: automation task authoring guide (bundled markdown).
//! External skills: markdown files discovered in `<cwd>/skills`,
//! `<cwd>/.skills` and the user-configured skill directory. Supported layouts:
//! `<dir>/<name>.md` or `<dir>/<name>/SKILL.md` with optional YAML-ish
//! frontmatter (`name:`, `description:`). External skills are reference
//! documentation only and never executed.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use walkdir::WalkDir;

use super::model::AiConfig;
use super::redact::truncate_text;

const AUTOMATION_TASK_DOC: &str = include_str!("skills/automation-task.md");
const SECTION_MARKER: &str = "<!-- section:";
const BUILTIN_AUTOMATION_ID: &str = "automation-task-authoring";
const BUILTIN_AUTOMATION_NAME: &str = "自动化任务构建指南";
const MAX_SKILL_BYTES: u64 = 256 * 1024;
const MAX_SKILL_CHARS: usize = 32_000;
const MAX_SKILLS: usize = 64;

fn sections(document: &str) -> Vec<(String, String)> {
    let mut result: Vec<(String, String)> = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_body = String::new();
    for line in document.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(SECTION_MARKER)
            && let Some(name) = rest
                .strip_suffix("-->")
                .map(str::trim)
                .filter(|name| !name.is_empty())
        {
            if let Some(previous) = current_name.take() {
                result.push((previous, current_body.trim().to_owned()));
            }
            current_name = Some(name.to_owned());
            current_body.clear();
            continue;
        }
        if current_name.is_some() {
            current_body.push_str(line);
            current_body.push('\n');
        }
    }
    if let Some(previous) = current_name {
        result.push((previous, current_body.trim().to_owned()));
    }
    result
}

fn extract_section(document: &str, wanted: &str) -> Option<String> {
    let parts = sections(document);
    parts
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
        .map(|(_, body)| body.clone())
}

fn section_names(document: &str) -> Vec<String> {
    sections(document)
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

/// Return the built-in automation task authoring skill, optionally limited to
/// one section. Passing `None` / `"all"` returns the complete guide.
pub fn automation_task_skill(section: Option<&str>) -> Result<Value, String> {
    let parts = sections(AUTOMATION_TASK_DOC);
    let available: Vec<&str> = parts.iter().map(|(name, _)| name.as_str()).collect();
    let requested = section
        .map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("all"));
    let content = match requested {
        None => AUTOMATION_TASK_DOC.trim().to_owned(),
        Some(name) => {
            let normalized = name.to_ascii_lowercase();
            parts
                .iter()
                .find(|(candidate, _)| candidate.eq_ignore_ascii_case(&normalized))
                .map(|(_, body)| body.clone())
                .ok_or_else(|| {
                    format!(
                        "未知的 skill 章节“{name}”。可用章节：all, {}",
                        available.join(", ")
                    )
                })?
        }
    };
    Ok(json!({
        "skill": BUILTIN_AUTOMATION_ID,
        "name": BUILTIN_AUTOMATION_NAME,
        "source": "builtin",
        "builtin": true,
        "version": env!("CARGO_PKG_VERSION"),
        "section": requested.unwrap_or("all"),
        "availableSections": available,
        "content": content,
    }))
}

// ---------------------------------------------------------------------------
// External skills

struct ExternalSkill {
    id: String,
    name: String,
    description: String,
    source: String,
    path: String,
    body: String,
}

struct ParsedSkill {
    name: Option<String>,
    description: Option<String>,
    body: String,
}

fn parse_frontmatter(raw: &str) -> ParsedSkill {
    let normalized = raw
        .strip_prefix('\u{feff}')
        .unwrap_or(raw)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    if lines.first().map(|line| line.trim()) != Some("---") {
        return ParsedSkill {
            name: None,
            description: None,
            body: normalized.trim().to_owned(),
        };
    }
    let Some(end) = lines
        .iter()
        .enumerate()
        .skip(1)
        .find_map(|(index, line)| (line.trim() == "---").then_some(index))
    else {
        return ParsedSkill {
            name: None,
            description: None,
            body: normalized.trim().to_owned(),
        };
    };
    let mut name = None;
    let mut description = None;
    for line in &lines[1..end] {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .trim()
            .to_owned();
        if value.is_empty() {
            continue;
        }
        match key.trim().to_ascii_lowercase().as_str() {
            "name" => name = Some(value),
            "description" => description = Some(value),
            _ => {}
        }
    }
    let body = lines[end + 1..].join("\n");
    ParsedSkill {
        name,
        description,
        body: body.trim().to_owned(),
    }
}

fn skill_id_from(value: &str) -> String {
    let mut output = String::new();
    for character in value.trim().chars() {
        if character.is_alphanumeric() {
            for lower in character.to_lowercase() {
                output.push(lower);
            }
        } else if !output.ends_with('-') && !output.is_empty() {
            output.push('-');
        }
    }
    let output = output.trim_matches('-').to_owned();
    if output.is_empty() {
        "skill".to_owned()
    } else {
        output
    }
}

fn describe_body(body: &str) -> String {
    let line = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with("<!--"))
        .unwrap_or("外部 Skill 文档");
    truncate_text(line, 160)
}

fn expand_home(value: &str) -> PathBuf {
    if (value == "~" || value.starts_with("~/") || value.starts_with("~\\"))
        && let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
    {
        let mut path = PathBuf::from(home);
        if value.len() > 1 {
            path.push(&value[2..]);
        }
        return path;
    }
    PathBuf::from(value)
}

fn resolve_skill_dirs(config: &AiConfig, cwd: &Path) -> Vec<(PathBuf, &'static str)> {
    let mut dirs: Vec<(PathBuf, &'static str)> = Vec::new();
    let configured = config.skills_dir.trim();
    if !configured.is_empty() {
        let expanded = expand_home(configured);
        let path = if expanded.is_absolute() {
            expanded
        } else {
            cwd.join(expanded)
        };
        dirs.push((path, "configured"));
    }
    if config.skills_from_cwd {
        dirs.push((cwd.join("skills"), "cwd"));
        dirs.push((cwd.join(".skills"), "cwd"));
    }
    let mut seen = BTreeSet::new();
    dirs.into_iter()
        .filter(|(path, _)| {
            let key = path.to_string_lossy().to_lowercase();
            seen.insert(key)
        })
        .collect()
}

fn scan_skill_dir(
    root: &Path,
    source: &str,
    warnings: &mut Vec<String>,
    seen_ids: &mut BTreeSet<String>,
    out: &mut Vec<ExternalSkill>,
) {
    if !root.exists() {
        if source == "configured" {
            warnings.push(format!("配置的外部 Skill 目录不存在: {}", root.display()));
        }
        return;
    }
    if !root.is_dir() {
        warnings.push(format!("外部 Skill 路径不是目录: {}", root.display()));
        return;
    }
    let mut files: Vec<PathBuf> = WalkDir::new(root)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .collect();
    files.sort();
    for path in files {
        if out.len() >= MAX_SKILLS {
            warnings.push(format!(
                "外部 Skill 数量超过上限 {MAX_SKILLS}，其余文件已忽略"
            ));
            break;
        }
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let parent = path.parent().unwrap_or(root);
        let is_skill_md = file_name.eq_ignore_ascii_case("SKILL.md");
        let is_root_markdown = parent == root && matches!(extension.as_str(), "md" | "markdown");
        if !is_skill_md && !is_root_markdown {
            continue;
        }
        let metadata = match std::fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        if metadata.len() > MAX_SKILL_BYTES {
            warnings.push(format!(
                "跳过过大的 Skill 文件（>{MAX_SKILL_BYTES} bytes）: {}",
                path.display()
            ));
            continue;
        }
        let raw = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                warnings.push(format!("读取 Skill 文件失败 {}: {error}", path.display()));
                continue;
            }
        };
        let parsed = parse_frontmatter(&raw);
        let fallback_name = if is_skill_md {
            parent
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("skill")
                .to_owned()
        } else {
            path.file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("skill")
                .to_owned()
        };
        let display_name = parsed.name.unwrap_or(fallback_name);
        let id = skill_id_from(&display_name);
        if id == BUILTIN_AUTOMATION_ID || !seen_ids.insert(id.clone()) {
            warnings.push(format!("跳过重复的 Skill id“{id}”: {}", path.display()));
            continue;
        }
        let description = parsed
            .description
            .unwrap_or_else(|| describe_body(&parsed.body));
        out.push(ExternalSkill {
            id,
            name: display_name,
            description,
            source: source.to_owned(),
            path: path.to_string_lossy().into_owned(),
            body: parsed.body,
        });
    }
}

fn collect_external_skills(
    config: &AiConfig,
    cwd: &Path,
    warnings: &mut Vec<String>,
) -> (Vec<(PathBuf, &'static str)>, Vec<ExternalSkill>) {
    let dirs = resolve_skill_dirs(config, cwd);
    let mut seen_ids = BTreeSet::new();
    let mut skills = Vec::new();
    for (dir, source) in &dirs {
        scan_skill_dir(dir, source, warnings, &mut seen_ids, &mut skills);
    }
    (dirs, skills)
}

fn external_skill_json(skill: &ExternalSkill) -> Value {
    let sections = section_names(&skill.body);
    let mut value = json!({
        "id": skill.id,
        "name": skill.name,
        "description": skill.description,
        "source": skill.source,
        "path": skill.path,
        "builtin": false,
    });
    if !sections.is_empty() {
        value["sections"] = json!(sections);
    }
    value
}

fn builtin_skill_json() -> Value {
    json!({
        "id": BUILTIN_AUTOMATION_ID,
        "name": BUILTIN_AUTOMATION_NAME,
        "description": "Modbus Tool 自动化任务构建权威指南：任务包结构、YAML 字段、12 种步骤动作、模板/表达式、内置变量、示例与常见错误",
        "source": "builtin",
        "builtin": true,
        "sections": section_names(AUTOMATION_TASK_DOC),
    })
}

fn list_skills_for(config: &AiConfig, cwd: &Path) -> Value {
    let mut warnings = Vec::new();
    let (dirs, external) = collect_external_skills(config, cwd, &mut warnings);
    let mut skills = vec![builtin_skill_json()];
    for skill in &external {
        skills.push(external_skill_json(skill));
    }
    let directories: Vec<Value> = dirs
        .iter()
        .map(|(path, source)| {
            json!({
                "path": path.to_string_lossy(),
                "source": source,
                "exists": path.is_dir(),
            })
        })
        .collect();
    json!({
        "skills": skills,
        "directories": directories,
        "warnings": warnings,
        "hint": "使用 skill_read 按 id 或 name 读取 skill 内容；内置自动化任务指南也可直接用 automation_task_skill 读取。外部 skill 仅作为参考文档。",
    })
}

fn read_skill_for(
    config: &AiConfig,
    cwd: &Path,
    query: &str,
    section: Option<&str>,
) -> Result<Value, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("缺少 skill 名称或 id".to_owned());
    }
    let key = trimmed.to_ascii_lowercase();
    if key == BUILTIN_AUTOMATION_ID
        || key == "automation-task"
        || key == "automation_task"
        || key == "automation task authoring"
        || key == BUILTIN_AUTOMATION_NAME.to_lowercase()
    {
        return automation_task_skill(section);
    }
    let mut warnings = Vec::new();
    let (_, external) = collect_external_skills(config, cwd, &mut warnings);
    let wanted_section = section
        .map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("all"));
    let found = external.iter().find(|skill| {
        skill.id.eq_ignore_ascii_case(&key)
            || skill.name.to_ascii_lowercase() == key
            || skill_id_from(&skill.name) == skill_id_from(trimmed)
    });
    let Some(skill) = found else {
        let mut names: Vec<String> = vec![BUILTIN_AUTOMATION_ID.to_owned()];
        names.extend(external.iter().map(|skill| skill.id.clone()));
        return Err(format!(
            "未找到 Skill“{trimmed}”。可用 Skill：{}。可调用 skills_list 查看详情。",
            names.join(", ")
        ));
    };
    let available = section_names(&skill.body);
    let content = match wanted_section {
        None => skill.body.clone(),
        Some(name) => {
            if available.is_empty() {
                return Err(format!(
                    "Skill“{}”不支持 section 分节，请省略 section 读取全文",
                    skill.name
                ));
            }
            extract_section(&skill.body, name).ok_or_else(|| {
                format!(
                    "Skill“{}”没有章节“{name}”。可用章节：all, {}",
                    skill.name,
                    available.join(", ")
                )
            })?
        }
    };
    let content = truncate_text(&content, MAX_SKILL_CHARS);
    let mut value = json!({
        "skill": skill.id,
        "name": skill.name,
        "description": skill.description,
        "source": skill.source,
        "path": skill.path,
        "builtin": false,
        "section": wanted_section.unwrap_or("all"),
        "availableSections": available,
        "content": content,
    });
    if !warnings.is_empty() {
        value["warnings"] = json!(warnings);
    }
    Ok(value)
}

fn current_cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Tool handler backing `skills_list`.
pub fn list_skills_json(config: &AiConfig) -> Value {
    list_skills_for(config, &current_cwd())
}

/// Tool handler backing `skill_read`.
pub fn read_skill_json(
    config: &AiConfig,
    query: &str,
    section: Option<&str>,
) -> Result<Value, String> {
    read_skill_for(config, &current_cwd(), query, section)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_all_sections_and_extracts_single_section() {
        let names: Vec<String> = sections(AUTOMATION_TASK_DOC)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        for expected in [
            "overview",
            "package",
            "schema",
            "actions",
            "expressions",
            "examples",
            "pitfalls",
        ] {
            assert!(names.contains(&expected.to_owned()), "missing {expected}");
        }
        let full = automation_task_skill(None).expect("full skill");
        assert!(
            full["content"]
                .as_str()
                .unwrap_or_default()
                .contains("tasks:")
        );
        let pitfalls = automation_task_skill(Some("pitfalls")).expect("pitfalls");
        let content = pitfalls["content"].as_str().unwrap_or_default();
        assert!(content.contains("fail_msg"));
        assert!(!content.contains("package.json"));
        assert!(automation_task_skill(Some("unknown")).is_err());
    }

    #[test]
    fn every_yaml_example_in_the_skill_is_valid() {
        let mut blocks: Vec<String> = Vec::new();
        let mut current: Option<String> = None;
        for line in AUTOMATION_TASK_DOC.lines() {
            let trimmed = line.trim();
            if let Some(block) = current.as_mut() {
                if trimmed == "```" {
                    blocks.push(std::mem::take(block));
                    current = None;
                } else {
                    block.push_str(line);
                    block.push('\n');
                }
            } else if trimmed == "```yaml" {
                current = Some(String::new());
            }
        }
        assert!(!blocks.is_empty(), "skill must include YAML examples");
        for (index, block) in blocks.iter().enumerate() {
            ssh_automation::TaskFile::load_from_str(block).unwrap_or_else(|error| {
                panic!("skill YAML example #{index} invalid: {error}\n{block}")
            });
        }
    }

    #[test]
    fn scans_external_skills_from_cwd_and_configured_dirs() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cwd = temp.path().join("work");
        std::fs::create_dir_all(cwd.join("skills")).expect("cwd skills");
        std::fs::write(
            cwd.join("skills/deploy.md"),
            "---\nname: Deploy Guide\ndescription: How to deploy services\n---\n# Deploy\nRun checks first.\n",
        )
        .expect("deploy skill");
        std::fs::create_dir_all(cwd.join("skills/team")).expect("team dir");
        std::fs::write(
            cwd.join("skills/team/SKILL.md"),
            "# Team Rules\n<!-- section: intro -->\nIntro body\n<!-- section: checks -->\nChecks body\n",
        )
        .expect("team skill");

        let configured = temp.path().join("configured-skills");
        std::fs::create_dir_all(&configured).expect("configured dir");
        std::fs::write(configured.join("policy.md"), "Only allow canary deploys.\n")
            .expect("policy skill");

        let config = AiConfig {
            skills_from_cwd: true,
            skills_dir: configured.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let listed = list_skills_for(&config, &cwd);
        let skills = listed["skills"].as_array().expect("skills array");
        let ids: Vec<&str> = skills
            .iter()
            .filter_map(|skill| skill["id"].as_str())
            .collect();
        assert!(ids.contains(&"automation-task-authoring"));
        assert!(ids.contains(&"deploy-guide"));
        assert!(ids.contains(&"team"));
        assert!(ids.contains(&"policy"));
        let deploy = skills
            .iter()
            .find(|skill| skill["id"] == "deploy-guide")
            .expect("deploy entry");
        assert_eq!(deploy["name"], "Deploy Guide");
        assert_eq!(deploy["description"], "How to deploy services");
        assert_eq!(deploy["source"], "cwd");
        let policy = skills
            .iter()
            .find(|skill| skill["id"] == "policy")
            .expect("policy entry");
        assert_eq!(policy["source"], "configured");

        let public = read_skill_for(&config, &cwd, "Deploy Guide", None).expect("read deploy");
        assert_eq!(public["builtin"], false);
        let content = public["content"].as_str().unwrap_or_default();
        assert!(content.contains("# Deploy"));
        assert!(!content.contains("description: How to deploy"));

        let section = read_skill_for(&config, &cwd, "team", Some("checks")).expect("section");
        assert!(
            section["content"]
                .as_str()
                .unwrap_or_default()
                .contains("Checks body")
        );
        assert!(read_skill_for(&config, &cwd, "team", Some("missing")).is_err());
    }

    #[test]
    fn disables_cwd_skills_when_switch_is_off() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cwd = temp.path().join("work");
        std::fs::create_dir_all(cwd.join("skills")).expect("cwd skills");
        std::fs::write(cwd.join("skills/local.md"), "local doc").expect("local skill");
        let config = AiConfig {
            skills_from_cwd: false,
            skills_dir: String::new(),
            ..Default::default()
        };
        let listed = list_skills_for(&config, &cwd);
        let skills = listed["skills"].as_array().expect("skills array");
        assert_eq!(skills.len(), 1);
        assert!(read_skill_for(&config, &cwd, "local", None).is_err());
    }
}
