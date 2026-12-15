//! Pure line-level editing for the `lineinfile` step.
//!
//! The editor only consumes and returns strings so the risky parts (matching,
//! insertion point, final newline, CRLF preservation) can be tested without an
//! SSH server.

use regex::Regex;

use crate::error::{EngineError, Result};

pub const LINE_STATE_PRESENT: &str = "present";
pub const LINE_STATE_ABSENT: &str = "absent";
pub const LINE_INSERT_BOF: &str = "BOF";
pub const LINE_INSERT_EOF: &str = "EOF";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditResult {
    pub content: String,
    pub changed: bool,
    pub fell_back: bool,
}

#[derive(Debug, Clone)]
pub struct LineEditor {
    line: String,
    state: String,
    matcher: Option<Regex>,
    after: String,
    insert_after_regex: Option<Regex>,
}

impl LineEditor {
    /// Build an editor from already-rendered field values.
    pub fn new(line: &str, state: &str, regexp: &str, insert_after: &str) -> Result<Self> {
        let state = if state.is_empty() {
            LINE_STATE_PRESENT.to_owned()
        } else {
            state.to_owned()
        };
        let matcher = if regexp.is_empty() {
            None
        } else {
            Some(Regex::new(regexp).map_err(|error| {
                EngineError::new(format!("lineinfile regexp 不是合法正则: {error}"))
            })?)
        };
        let insert_after_regex = match insert_after {
            "" | LINE_INSERT_BOF | LINE_INSERT_EOF => None,
            other => Some(Regex::new(other).map_err(|error| {
                EngineError::new(format!(
                    "lineinfile insertafter 既不是 BOF/EOF 也不是合法正则: {error}"
                ))
            })?),
        };
        Ok(Self {
            line: line.to_owned(),
            state,
            matcher,
            after: insert_after.to_owned(),
            insert_after_regex,
        })
    }

    pub fn is_absent(&self) -> bool {
        self.state == LINE_STATE_ABSENT
    }

    pub fn matches(&self, line: &str) -> bool {
        match &self.matcher {
            Some(regex) => regex.is_match(line),
            None => line == self.line,
        }
    }

    pub fn describe(&self) -> String {
        if self.is_absent() {
            if let Some(regex) = &self.matcher {
                return format!("删除匹配 {:?} 的行", regex.as_str());
            }
            return format!("删除等于 {:?} 的行", self.line);
        }
        if let Some(regex) = &self.matcher {
            return format!(
                "确保匹配 {:?} 的行等于 {:?}（多余的匹配行一并删除）",
                regex.as_str(),
                self.line
            );
        }
        format!("确保存在 {:?}", self.line)
    }

    pub fn insert_desc(&self) -> String {
        if self.after == LINE_INSERT_BOF {
            return "文件开头".to_owned();
        }
        if let Some(regex) = &self.insert_after_regex {
            return format!(
                "最后一个匹配 {:?} 的行之后（一行都没匹配上则退回文件末尾）",
                regex.as_str()
            );
        }
        "文件末尾".to_owned()
    }

    pub fn apply(&self, content: &str) -> EditResult {
        let mut file = LineFile::parse(content);
        let was_empty = file.lines.is_empty();

        if self.is_absent() {
            let kept: Vec<String> = file
                .lines
                .iter()
                .filter(|line| !self.matches(line))
                .cloned()
                .collect();
            if kept.len() == file.lines.len() {
                return EditResult {
                    content: content.to_owned(),
                    changed: false,
                    fell_back: false,
                };
            }
            file.lines = kept;
            if was_empty {
                file.final_newline = true;
            }
            return EditResult {
                content: file.render(),
                changed: true,
                fell_back: false,
            };
        }

        let mut last: Option<usize> = None;
        for (index, line) in file.lines.iter().enumerate() {
            if self.matches(line) {
                last = Some(index);
            }
        }

        if let Some(last) = last {
            let mut out = Vec::with_capacity(file.lines.len());
            let mut changed = false;
            for (index, line) in file.lines.iter().enumerate() {
                if index == last {
                    out.push(self.line.clone());
                    if line != &self.line {
                        changed = true;
                    }
                } else if self.matches(line) {
                    changed = true;
                } else {
                    out.push(line.clone());
                }
            }
            if !changed {
                return EditResult {
                    content: content.to_owned(),
                    changed: false,
                    fell_back: false,
                };
            }
            file.lines = out;
            return EditResult {
                content: file.render(),
                changed: true,
                fell_back: false,
            };
        }

        let mut at = file.lines.len();
        let mut fell_back = false;
        if self.after == LINE_INSERT_BOF {
            at = 0;
        } else if let Some(regex) = &self.insert_after_regex {
            let last_after = file
                .lines
                .iter()
                .enumerate()
                .filter(|(_, line)| regex.is_match(line))
                .map(|(index, _)| index)
                .next_back();
            match last_after {
                Some(index) => at = index + 1,
                None => fell_back = true,
            }
        }

        file.lines.insert(at, self.line.clone());
        if was_empty {
            file.final_newline = true;
        }
        EditResult {
            content: file.render(),
            changed: true,
            fell_back,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct LineFile {
    lines: Vec<String>,
    ending: String,
    final_newline: bool,
}

impl LineFile {
    fn parse(content: &str) -> Self {
        if content.is_empty() {
            return Self {
                lines: Vec::new(),
                ending: "\n".to_owned(),
                final_newline: false,
            };
        }

        let final_newline = content.ends_with('\n');
        let ending = if let Some(index) = content.find('\n') {
            if index > 0 && content.as_bytes()[index - 1] == b'\r' {
                "\r\n"
            } else {
                "\n"
            }
        } else {
            "\n"
        };

        let body = if final_newline {
            &content[..content.len() - 1]
        } else {
            content
        };
        let mut lines: Vec<String> = body.split('\n').map(str::to_owned).collect();
        if ending == "\r\n" {
            for line in &mut lines {
                if let Some(stripped) = line.strip_suffix('\r') {
                    *line = stripped.to_owned();
                }
            }
        }
        Self {
            lines,
            ending: ending.to_owned(),
            final_newline,
        }
    }

    fn render(&self) -> String {
        if self.lines.is_empty() {
            return String::new();
        }
        let mut out = self.lines.join(&self.ending);
        if self.final_newline {
            out.push_str(&self.ending);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_line_and_keeps_final_newline() {
        let editor = LineEditor::new("Port 22", "", "", "").unwrap();
        let result = editor.apply("Host x\n");
        assert!(result.changed);
        assert_eq!(result.content, "Host x\nPort 22\n");
    }

    #[test]
    fn replaces_last_match_and_removes_duplicates() {
        let editor = LineEditor::new("Port 22", "", "^Port ", "").unwrap();
        let result = editor.apply("Port 1\nOther\nPort 2\n");
        assert!(result.changed);
        assert_eq!(result.content, "Other\nPort 22\n");
    }

    #[test]
    fn removes_matching_lines() {
        let editor = LineEditor::new("", "absent", "^drop ", "").unwrap();
        let result = editor.apply("keep\ndrop me\nkeep2\n");
        assert!(result.changed);
        assert_eq!(result.content, "keep\nkeep2\n");
    }

    #[test]
    fn absent_is_noop_when_nothing_matches() {
        let editor = LineEditor::new("", "absent", "^drop ", "").unwrap();
        let content = "keep\nkeep2\n";
        let result = editor.apply(content);
        assert!(!result.changed);
        assert_eq!(result.content, content);
    }

    #[test]
    fn preserves_crlf_when_modifying() {
        let editor = LineEditor::new("b", "", "", "").unwrap();
        let result = editor.apply("a\r\nb\r\n");
        assert!(!result.changed);
        assert_eq!(result.content, "a\r\nb\r\n");

        let editor = LineEditor::new("c", "", "", "");
        let editor = editor.unwrap();
        let result = editor.apply("a\r\nb\r\n");
        assert!(result.changed);
        assert_eq!(result.content, "a\r\nb\r\nc\r\n");
    }

    #[test]
    fn inserts_after_last_matching_line_else_falls_back() {
        let editor = LineEditor::new("new", "", "", "^Section").unwrap();
        let result = editor.apply("Section A\nx\nSection B\ny\n");
        assert_eq!(result.content, "Section A\nx\nSection B\nnew\ny\n");
        assert!(!result.fell_back);

        let result = editor.apply("x\ny\n");
        assert_eq!(result.content, "x\ny\nnew\n");
        assert!(result.fell_back);
    }

    #[test]
    fn inserts_at_bof() {
        let editor = LineEditor::new("first", "", "", "BOF").unwrap();
        let result = editor.apply("a\n");
        assert_eq!(result.content, "first\na\n");
    }

    #[test]
    fn empty_file_gets_final_newline() {
        let editor = LineEditor::new("only", "", "", "").unwrap();
        let result = editor.apply("");
        assert_eq!(result.content, "only\n");
    }
}
