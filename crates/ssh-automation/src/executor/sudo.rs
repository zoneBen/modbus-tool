/// Escape a single quote for use inside a single-quoted shell string.
pub fn escape_single_quote(value: &str) -> String {
    value.replace('\'', "'\\''")
}

/// Quote one shell argument with single quotes.
pub fn escape_shell_arg(value: &str) -> String {
    format!("'{}'", escape_single_quote(value))
}

/// Wrap a command as `echo '<password>' | sudo -S sh -c '<command>'`.
pub fn sudo_wrap(password: &str, command: &str) -> String {
    format!(
        "echo '{}' | sudo -S sh -c '{}'",
        escape_single_quote(password),
        escape_single_quote(command)
    )
}

pub fn become_wrap(command: &str, become_on: bool, user: &str, password: &str) -> String {
    if become_on && user != "root" {
        sudo_wrap(password, command)
    } else {
        command.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_inside_sudo_wrapper() {
        assert_eq!(escape_single_quote("a'b"), "a'\\''b");
        let wrapped = sudo_wrap("p'w", "echo 'x'");
        assert_eq!(wrapped, "echo 'p'\\''w' | sudo -S sh -c 'echo '\\''x'\\'''");
    }

    #[test]
    fn non_root_become_is_wrapped() {
        assert_eq!(become_wrap("id", false, "root", "x"), "id");
        assert_eq!(become_wrap("id", true, "root", "x"), "id");
        assert!(become_wrap("id", true, "ops", "x").starts_with("echo 'x' | sudo -S"));
    }
}
