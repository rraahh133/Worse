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

/// Profile of the base `agy` agent (always listed, cannot be removed).
pub const DEFAULT: &str = "default";
const DIR: &str = "agy-profiles";
/// agy reads this instead of the OS credential store when it is set (agy >= 1.5.16).
const FORCE_FILE: &str = "AGY_CLI_FORCE_FILE_TOKEN_STORAGE";
/// Google sign-in method agy offers over ACP.
const GOOGLE: &str = "oauth-personal";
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
    dir(home, id)
        .join(".gemini")
        .join("antigravity-cli")
        .join("antigravity-oauth-token")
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
    let env = crate::agy_browser::with_real_home_browser(
        &dir(home, id),
        real_home().as_deref(),
        crate::tools::with_path(&env(home, id)),
    );
    let connection = AcpConnection::spawn(&program, args, &env, 0, Box::new(|| {}))
        .map_err(|e| format!("agy did not start: {e}"))?;
    let result = authenticate(&connection).await;
    connection.shutdown().await;
    result?;
    if signed_in(home, id) {
        Ok(())
    } else {
        Err("agy finished the sign-in but wrote no login for this account; your agy version may not \
             support separate accounts yet (update agy and try again)"
            .into())
    }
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
