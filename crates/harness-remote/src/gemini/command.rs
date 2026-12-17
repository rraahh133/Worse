//! `run_command` of the Gemini Web app: one shell command in the project folder, at most 45 s
//! (Gemini gives up on a tool call after about 60 s).

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

pub(crate) const DEFAULT_SECS: u64 = 30;
pub(crate) const MAX_SECS: u64 = 45;
const OUTPUT_MAX: usize = 30_000;

fn shell(command: &str) -> tokio::process::Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut process = if cfg!(windows) {
        let mut p = tokio::process::Command::new("powershell.exe");
        p.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; {command}"),
        ]);
        p
    } else {
        let mut p = tokio::process::Command::new("sh");
        p.args(["-c", command]);
        p
    };
    #[cfg(windows)]
    process.creation_flags(0x0800_0000);
    process
}

fn truncate(text: &str) -> String {
    if text.chars().count() <= OUTPUT_MAX {
        return text.to_owned();
    }
    let head: String = text.chars().take(OUTPUT_MAX / 2).collect();
    let tail: Vec<char> = text.chars().rev().take(OUTPUT_MAX / 2).collect();
    let tail: String = tail.into_iter().rev().collect();
    format!("{head}\n… [output truncated] …\n{tail}")
}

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

/// Runs `command` in `root`; the text holds the exit code and the combined output.
pub(crate) async fn run(root: &Path, command: &str, secs: u64) -> (bool, String) {
    let secs = secs.clamp(1, MAX_SECS);
    let child = shell(command)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let child = match child {
        Ok(child) => child,
        Err(e) => return (false, format!("could not start the shell: {e}")),
    };
    match tokio::time::timeout(Duration::from_secs(secs), child.wait_with_output()).await {
        Err(_) => (
            false,
            format!(
                "Timed out after {secs} s and was stopped. Long work (builds, servers, test suites) belongs to a \
                 Harness agent: call start_agent."
            ),
        ),
        Ok(Err(e)) => (false, e.to_string()),
        Ok(Ok(out)) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.trim().is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&err);
            }
            let code = out.status.code().map_or_else(|| "signal".to_owned(), |c| c.to_string());
            (out.status.success(), format!("exit code {code}\n{}", truncate(&text)))
        }
    }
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

    #[tokio::test]
    async fn runs_in_the_project() {
        let (ok, text) = super::run(&std::env::temp_dir(), "echo hi", 10).await;
        assert!(ok, "{text}");
        assert!(text.contains("hi"));
    }
}
