//! Portable `filepath.Base` / `filepath.Dir` equivalents.
//!
//! Go's Windows build treats both `/` and `\` as separators; these helpers do
//! the same on every platform so templates behave identically in tests.

fn is_sep(ch: char) -> bool {
    ch == '/' || ch == '\\'
}

/// `filepath.Base`: last element of the path.
pub(super) fn basename(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let trimmed = path.trim_end_matches(is_sep);
    if trimmed.is_empty() {
        // Path consisted only of separators; Base returns one separator.
        return path
            .chars()
            .next()
            .map(String::from)
            .unwrap_or_else(|| "/".to_owned());
    }
    match trimmed.rfind(is_sep) {
        Some(index) => trimmed[index + 1..].to_owned(),
        None => trimmed.to_owned(),
    }
}

/// `filepath.Dir`: all but the last element, cleaned.
pub(super) fn dirname(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    // Walk back to the final separator. Go's Dir keeps a trailing separator
    // (then Cleans it), so the separator at the end still counts here.
    let mut last_sep: Option<usize> = None;
    let mut pos = path.len();
    while pos > 0 {
        let ch = path[..pos].chars().next_back().expect("non-empty");
        pos -= ch.len_utf8();
        if is_sep(ch) {
            last_sep = Some(pos);
            break;
        }
    }
    let slice = match last_sep {
        Some(sep) => &path[..=sep],
        None => "",
    };
    let cleaned = clean(slice);
    if cleaned.is_empty() {
        ".".to_owned()
    } else {
        cleaned
    }
}

/// Minimal `filepath.Clean` for the shapes that show up in templates.
fn clean(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let leading: String = path.chars().take_while(|c| is_sep(*c)).collect();
    let body: String = path
        .trim_start_matches(is_sep)
        .trim_end_matches(is_sep)
        .to_owned();
    if body.is_empty() {
        let first = leading.chars().next().unwrap_or('/');
        return first.to_string();
    }
    let mut out = String::new();
    if !leading.is_empty() {
        out.push(leading.chars().next().unwrap());
    }
    let mut prev_sep = false;
    for ch in body.chars() {
        if is_sep(ch) {
            if !prev_sep {
                out.push(ch);
            }
            prev_sep = true;
        } else {
            out.push(ch);
            prev_sep = false;
        }
    }
    if out.is_empty() { ".".to_owned() } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_matches_go() {
        assert_eq!(basename(""), ".");
        assert_eq!(basename("/"), "/");
        assert_eq!(basename("a"), "a");
        assert_eq!(basename("a/b/"), "b");
        assert_eq!(basename("/a/b"), "b");
        assert_eq!(basename("a\\b"), "b");
        assert_eq!(basename("///"), "/");
    }

    #[test]
    fn dir_matches_go() {
        assert_eq!(dirname(""), ".");
        assert_eq!(dirname("a"), ".");
        assert_eq!(dirname("a/b"), "a");
        assert_eq!(dirname("a/b/"), "a/b");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(dirname("/"), "/");
        assert_eq!(dirname("a\\b"), "a");
        assert_eq!(dirname("a/b/c"), "a/b");
    }
}
