//! Outbound redaction and truncation helpers for AI tool output.

use std::sync::OnceLock;

use regex::Regex;

struct Patterns {
    key_value: Regex,
    bearer: Regex,
    private_key: Regex,
}

fn patterns() -> &'static Patterns {
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();
    PATTERNS.get_or_init(|| Patterns {
        key_value: Regex::new(
            r#"(?i)\b(password|passwd|pwd|passphrase|secret|token|api[_-]?key)\b\s*[:=]\s*[^\s,;'"}\]]+"#,
        )
        .expect("valid key=value redaction regex"),
        bearer: Regex::new(r"(?i)(authorization\s*:\s*(?:bearer|basic)\s+)[A-Za-z0-9._~+/=-]+")
            .expect("valid authorization redaction regex"),
        private_key: Regex::new(
            r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
        )
        .expect("valid private key redaction regex"),
    })
}

/// Replace obvious credential material in text before it reaches the model or
/// the audit log.
pub fn scrub(text: &str) -> String {
    let patterns = patterns();
    let step1 = patterns
        .key_value
        .replace_all(text, |captures: &regex::Captures| {
            format!("{}=***", &captures[1])
        });
    let step2 = patterns.bearer.replace_all(&step1, "${1}***");
    patterns
        .private_key
        .replace_all(
            &step2,
            "-----BEGIN PRIVATE KEY-----***-----END PRIVATE KEY-----",
        )
        .into_owned()
}

/// Truncate to at most `max_chars` characters (not bytes).
pub fn truncate_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut output: String = text.chars().take(max_chars).collect();
    output.push_str("\n...[内容已截断]");
    output
}

/// Truncate and scrub in one step.
pub fn safe_text(text: &str, max_chars: usize) -> String {
    truncate_text(&scrub(text), max_chars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_common_secret_shapes() {
        let text = "password=hunter2 token: abc.def Authorization: Bearer sk-1234567890";
        let cleaned = scrub(text);
        assert!(!cleaned.contains("hunter2"));
        assert!(!cleaned.contains("abc.def"));
        assert!(!cleaned.contains("sk-1234567890"));
        assert!(cleaned.contains("password=***"));
        assert!(cleaned.contains("Authorization: Bearer ***"));
    }

    #[test]
    fn scrubs_private_key_blocks() {
        let key = "-----BEGIN RSA PRIVATE KEY-----\nabcdef\n-----END RSA PRIVATE KEY-----";
        let cleaned = scrub(key);
        assert!(!cleaned.contains("abcdef"));
        assert!(cleaned.contains("PRIVATE KEY"));
    }

    #[test]
    fn truncates_by_character_count() {
        let text = "你好世界";
        assert_eq!(truncate_text(text, 10), text);
        let short = truncate_text(text, 2);
        assert!(short.starts_with("你好"));
        assert!(short.ends_with("[内容已截断]"));
    }
}
