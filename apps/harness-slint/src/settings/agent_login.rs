//! Sign-in for agents whose login is their own CLI command (Codex: `codex login`), plus which file on the
//! Agents page counts as an agent's CLI rather than its ACP adapter. Harness never reads the credentials;
//! it only watches the login file's timestamp to refresh the status.

use std::path::Path;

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

/// Opens a console running `<cli> login` with `CODEX_HOME=<codex_home>` (stays open afterwards).
fn open_login(cli: &str, codex_home: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let child = std::process::Command::new("cmd")
            .args(["/C", "start", "Codex login", "cmd", "/K", cli, "login"])
            .env("CODEX_HOME", codex_home)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        super::accounts::reap(child);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        use super::terminal::sh_quote;
        let script = format!(
            "CODEX_HOME={} {} login",
            sh_quote(codex_home),
            sh_quote(cli)
        );
        super::accounts::reap(super::terminal::open(&script)?);
        Ok(())
    }
}

/// Signs a Codex account in: a console runs `codex login` with the account's `CODEX_HOME`; the account list
/// refreshes once `auth.json` is written. Harness never reads the file.
// 新功能：Codex 多账号，每个账号在自己的 CODEX_HOME 里登录（Default = 用户自己的 ~/.codex）。
pub(super) fn sign_in_codex(codex_home: &str, custom_cli: Option<String>) -> std::io::Result<()> {
    std::fs::create_dir_all(codex_home)?;
    let cli = resolve_cli("codex", custom_cli);
    open_login(&cli, codex_home)?;
    super::accounts::watch_file(Path::new(codex_home).join("auth.json"));
    Ok(())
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
