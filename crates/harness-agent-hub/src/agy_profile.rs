//! Isolated Antigravity (agy) logins: every Harness agy account runs with its own home folder
//! (`<home>/agy-profiles/<id>`) and `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1`, so agy keeps the login in a file under
//! that folder (`.gemini/antigravity-cli/antigravity-oauth-token`) instead of the one global credential-store
//! entry. Harness never reads or swaps the user's own agy login (memory `own-account-ecosystem`; the same
//! approach as T3 Code and Cindy).
//!
//! The base `agy` agent uses the [`DEFAULT`] profile; every other account has an `agy-account-<id>` agent. One
//! process per profile at a time: agy rewrites the token file without a lock, so two processes refreshing it
//! together can corrupt it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use crate::acp::{AcpConnection, ACP_PROTOCOL_VERSION};

mod login;

/// Profile of the base `agy` agent (always listed, cannot be removed).
pub const DEFAULT: &str = "default";
const DIR: &str = "agy-profiles";
/// agy reads this instead of the OS credential store when it is set (agy >= 1.5.16).
const FORCE_FILE: &str = "AGY_CLI_FORCE_FILE_TOKEN_STORAGE";
/// Google sign-in method agy offers over ACP.
const GOOGLE: &str = "oauth-personal";
/// Harness updates its own agy copy, so that copy must not replace itself.
pub(crate) const NO_SELF_UPDATE: &str = "AGY_CLI_DISABLE_AUTO_UPDATE";
const BLANK_PAGE: &str =
    "This agy version opens a blank sign-in page. Update agy to 1.6.2 or later in \
                          Settings > Agent updates, then sign in again.";
const VERSION_TIMEOUT: Duration = Duration::from_secs(15);
const INIT_TIMEOUT: Duration = Duration::from_secs(60);
/// The browser step waits for the user.
const AUTH_TIMEOUT: Duration = Duration::from_secs(300);
/// From the real home into each profile, so the commands agy runs still find git, ssh and npm settings.
const SHARED: &[&str] = &[".gitconfig", ".ssh", ".npmrc", ".config"];

#[must_use]
pub fn dir(home: &Path, id: &str) -> PathBuf {
    home.join(DIR).join(id)
}

/// The login file agy writes into a profile.
#[must_use]
pub fn token_path(home: &Path, id: &str) -> PathBuf {
    login::file(&dir(home, id))
}

/// Signs profile `id` out by deleting its login.
pub(crate) fn sign_out(home: &Path, id: &str) -> std::io::Result<()> {
    login::remove(&dir(home, id))
}

/// Puts back logins that were moved aside when Harness ended during a sign-in (hub start).
pub(crate) fn restore_logins(home: &Path) {
    let Ok(profiles) = std::fs::read_dir(home.join(DIR)) else {
        return;
    };
    for profile in profiles.flatten() {
        login::restore(&profile.path());
    }
}

#[must_use]
pub fn signed_in(home: &Path, id: &str) -> bool {
    token_path(home, id).is_file()
}

/// Environment of an agy process on profile `id`.
#[must_use]
pub fn env(home: &Path, id: &str) -> Vec<(String, String)> {
    let profile = dir(home, id).to_string_lossy().into_owned();
    vec![
        (NO_SELF_UPDATE.into(), "1".into()),
        (FORCE_FILE.into(), "1".into()),
        ("USERPROFILE".into(), profile.clone()),
        ("HOME".into(), profile),
    ]
}

/// Creates the profile folder and links the user's git / ssh / npm settings into it (once; errors are logged).
pub fn prepare(home: &Path, id: &str) {
    let profile = dir(home, id);
    if let Err(error) = std::fs::create_dir_all(&profile) {
        tracing::warn!(%error, profile = %profile.display(), "agy profile not created");
        return;
    }
    let Some(real) = real_home() else {
        return;
    };
    for name in SHARED {
        let (src, dst) = (real.join(name), profile.join(name));
        if !src.exists() || std::fs::symlink_metadata(&dst).is_ok() {
            continue;
        }
        let linked = if src.is_dir() {
            link_dir(&src, &dst)
        } else {
            std::fs::hard_link(&src, &dst).or_else(|_| std::fs::copy(&src, &dst).map(|_| ()))
        };
        if let Err(error) = linked {
            tracing::warn!(%error, file = %dst.display(), "agy profile link failed");
        }
    }
}

fn real_home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

#[cfg(windows)]
fn link_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Junctions need no admin rights or developer mode (unlike directory symlinks).
    let status = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(dst)
        .arg(src)
        .creation_flags(0x0800_0000)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "mklink /J exited with {status}"
        )))
    }
}

#[cfg(unix)]
fn link_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(src, dst)
}

#[cfg(not(any(windows, unix)))]
fn link_dir(_src: &Path, _dst: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other(
        "links not supported on this platform",
    ))
}

/// Signs profile `id` in with Google: a short-lived `agy acp` on that profile runs ACP `authenticate`
/// (agy opens the browser and writes the token file). The caller stops the profile's agent first.
///
/// # Errors
/// agy is missing, did not answer, or the sign-in failed or timed out (message for the user).
pub async fn sign_in(home: &Path, id: &str, program: &str, args: &[String]) -> Result<(), String> {
    prepare(home, id);
    let program = crate::agents::resolve_program(program)
        .ok_or_else(|| format!("{program} was not found; install the Antigravity CLI"))?;
    // 修复：agy 1.5.32 到 1.6.1 的登录页依赖一个它自己没有提供的 WebSocket，浏览器里只有一片空白；
    // 先查版本，直接告诉用户要更新，而不是让他对着空白页等 5 分钟。
    if blank_page(&version_of(&program).await) {
        return Err(BLANK_PAGE.into());
    }
    let env = crate::agy_browser::with_real_home_browser(
        &dir(home, id),
        real_home().as_deref(),
        crate::tools::with_path(&env(home, id)),
    );
    // 修复：重新登录时旧登录文件还在，agy 直接回答“已登录”，浏览器从不打开。
    // 先把旧登录移开；失败、超时或取消都会放回去。
    let aside = login::Aside::take(&dir(home, id))
        .map_err(|e| format!("The current login is in use and could not be replaced: {e}"))?;
    let connection = AcpConnection::spawn(&program, args, &env, 0, Box::new(|| {}))
        .map_err(|e| format!("agy did not start: {e}"))?;
    let result = authenticate(&connection).await;
    connection.shutdown().await;
    result?;
    if signed_in(home, id) {
        aside.discard();
        Ok(())
    } else {
        Err("agy finished the sign-in but wrote no login for this account; your agy version may not \
             support separate accounts yet (update agy and try again)"
            .into())
    }
}

/// Whether this agy version opens the blank sign-in page (antigravity-cli issue 2769, fixed in 1.6.2).
pub(crate) fn blank_page(version: &str) -> bool {
    use crate::managed::version::{is_newer, parse};
    parse(version).is_some_and(|v| !is_newer(&[1, 5, 32], &v) && is_newer(&[1, 6, 2], &v))
}

/// `agy --version`; empty when it does not answer.
pub(crate) async fn version_of(program: &Path) -> String {
    let mut command = tokio::process::Command::new(program);
    command
        .arg("--version")
        .env(NO_SELF_UPDATE, "1")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let Ok(Ok(output)) = tokio::time::timeout(VERSION_TIMEOUT, command.output()).await else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace()
        .find(|word| crate::managed::version::parse(word).is_some())
        .unwrap_or_default()
        .to_owned()
}

async fn authenticate(connection: &AcpConnection) -> Result<(), String> {
    let params = json!({
        "protocolVersion": ACP_PROTOCOL_VERSION,
        "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
        "clientInfo": {"name": "harness", "version": env!("CARGO_PKG_VERSION")}
    });
    tokio::time::timeout(INIT_TIMEOUT, connection.call("initialize", params))
        .await
        .map_err(|_| "agy did not answer".to_owned())?
        .map_err(|e| format!("agy did not start: {e}"))?;
    match tokio::time::timeout(
        AUTH_TIMEOUT,
        connection.call("authenticate", json!({ "methodId": GOOGLE })),
    )
    .await
    {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(format!("Sign-in failed: {e}")),
        Err(_) => Err("Sign-in timed out after 5 minutes".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_broken_versions_are_refused() {
        for version in ["1.5.32", "1.6.0", "1.6.1"] {
            assert!(blank_page(version), "{version}");
        }
        for version in ["1.5.24", "1.5.31", "1.6.2", "1.6.7", ""] {
            assert!(!blank_page(version), "{version}");
        }
    }

    #[test]
    fn each_account_gets_its_own_home_and_file_token() {
        let home = Path::new("H");
        let env = env(home, "sek2");
        assert!(env.contains(&(FORCE_FILE.into(), "1".into())));
        let profile = dir(home, "sek2").to_string_lossy().into_owned();
        assert!(env.contains(&("USERPROFILE".into(), profile.clone())));
        assert!(env.contains(&("HOME".into(), profile)));
        assert!(token_path(home, "sek2").starts_with(dir(home, "sek2")));
        assert_ne!(dir(home, "sek2"), dir(home, DEFAULT));
    }
}
