//! Command limits of the web AI apps: `run_command` (the API agent's own, `harness_api_agent::builtin`)
//! stops after 45 s here because `Gemini` and `ChatGPT` give up on a tool call after about 60 s.

use std::path::Path;

pub(crate) const MAX_SECS: u64 = 45;

/// True when the command names an absolute path that is not inside `root` (`~` counts as outside).
pub(crate) fn names_outside(root: &Path, command: &str) -> bool {
    let root = root.to_string_lossy().replace('\\', "/").to_lowercase();
    command
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '=' | '(' | ')' | ';' | '|'))
        .map(|t| t.replace('\\', "/").to_lowercase())
        .any(|t| {
            let bytes = t.as_bytes();
            let absolute = t.starts_with('~')
                || (t.starts_with('/') && !t.starts_with("//") && t.len() > 1)
                || (bytes.len() > 2
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && bytes[2] == b'/');
            absolute && !t.starts_with(&root)
        })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn outside_paths() {
        let root = Path::new("D:/proj");
        assert!(!super::names_outside(root, "cargo test"));
        assert!(!super::names_outside(root, "cat D:\\proj\\a.txt"));
        assert!(super::names_outside(root, "cat C:\\Windows\\win.ini"));
        assert!(super::names_outside(root, "ls ~/x"));
        assert!(super::names_outside(root, "cat /etc/passwd"));
    }
}
