//! Sign-in for agents whose login is their own CLI command (Codex: `codex login`), plus which file on the
//! Agents page counts as an agent's CLI rather than its ACP adapter. Harness never reads the credentials;
//! it only watches the login file's timestamp to refresh the status.

use super::{with_state, AgentsUi, AppWindow, ComponentHandle, SharedString};
use std::path::{Path, PathBuf};

/// The agent's own CLI program name (`claude`, `codex`), when it has one besides the ACP adapter.
pub(super) fn cli_name(id: &str) -> Option<&'static str> {
    if id == "claude-code" || id.starts_with("claude-code-") {
        Some("claude")
    } else if id == "codex" {
        Some("codex")
    } else {
        None
    }
}

/// Env var through which the ACP adapter takes the CLI path (only Claude's adapter has one).
pub fn cli_env(id: &str) -> Option<&'static str> {
    cli_name(id)
        .filter(|cli| *cli == "claude")
        .map(|_| "CLAUDE_CODE_EXECUTABLE")
}

/// True when the picked file is the agent's own CLI rather than its ACP adapter.
pub(super) fn is_agent_cli(id: &str, path: &Path) -> bool {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase());
    cli_name(id).is_some_and(|cli| stem.as_deref() == Some(cli))
}

/// The CLI to run: the user's CLI path, else the name found on PATH (absolute), else the bare name.
pub(super) fn resolve_cli(name: &str, custom: Option<String>) -> String {
    custom
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .or_else(|| {
            harness_agent_hub::agents::resolve_program(name)
                .map(|p| p.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| name.to_owned())
}

/// Codex's login file: `$CODEX_HOME/auth.json`, else `~/.codex/auth.json`.
fn codex_auth_file() -> Option<PathBuf> {
    let env = |key: &str| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let home = env("CODEX_HOME").or_else(|| {
        env("HOME")
            .or_else(|| env("USERPROFILE"))
            .map(|h| h.join(".codex"))
    })?;
    Some(home.join("auth.json"))
}

/// Opens a console running `<cli> login` (stays open afterwards).
fn open_login(cli: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let child = std::process::Command::new("cmd")
            .args(["/C", "start", "Codex login", "cmd", "/K", cli, "login"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        super::accounts::reap(child);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let script = format!("{} login", super::terminal::sh_quote(cli));
        super::accounts::reap(super::terminal::open(&script)?);
        Ok(())
    }
}

/// Re-reads the Agents overview once `file` is written, so "Signed in" shows without a restart.
fn watch(file: PathBuf) {
    const EVERY: std::time::Duration = std::time::Duration::from_secs(2);
    const ROUNDS: u32 = 450; // 15 minutes
    let stamp = move || std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    let before = stamp();
    std::thread::spawn(move || {
        for _ in 0..ROUNDS {
            std::thread::sleep(EVERY);
            let now = stamp();
            if now.is_some() && now != before {
                std::thread::sleep(EVERY);
                let _ = slint::invoke_from_event_loop(|| {
                    crate::bridge::send(crate::core::Command::AgentsOverview);
                });
                return;
            }
        }
    });
}

pub(super) fn wire(window: &AppWindow) {
    window.global::<AgentsUi>().on_login_agent(|id| {
        if id.as_str() != "codex" {
            return;
        }
        with_state(|s| {
            let ui = s.window.global::<AgentsUi>();
            let cli = resolve_cli("codex", s.settings.agent("codex").cli_path);
            match open_login(&cli) {
                Ok(()) => {
                    ui.set_login_error(SharedString::new());
                    if let Some(file) = codex_auth_file() {
                        watch(file);
                    }
                }
                Err(error) => ui.set_login_error(
                    format!("open console: {error}. Or run `codex login` in a terminal.").into(),
                ),
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_is_told_apart_from_the_adapter() {
        assert!(is_agent_cli("codex", Path::new("/usr/bin/codex")));
        assert!(!is_agent_cli("codex", Path::new("/usr/bin/codex-acp")));
        assert!(is_agent_cli("claude-code-2", Path::new("C:/x/claude.exe")));
        assert!(!is_agent_cli("agy", Path::new("/usr/bin/codex")));
        assert_eq!(cli_env("codex"), None);
        assert_eq!(cli_env("claude-code"), Some("CLAUDE_CODE_EXECUTABLE"));
    }
}
