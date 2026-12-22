//! Keeps an idle Claude Code login alive for usage checks: when the access token is expired (or about to
//! be), refresh it with the profile's own refresh token, the same OAuth grant the CLI uses, and write the
//! new tokens back into that profile's `.credentials.json`. Tokens only go into the request body and the
//! file; they are never logged.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{json, Value};

const TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
/// Refresh this long before `expiresAt`, so a check never races the expiry.
const EARLY_MS: u64 = 5 * 60 * 1000;

/// True when the login in `oauth` (`claudeAiOauth`) is expired or expires within a few minutes.
pub(super) fn due(oauth: &Value, now_ms: u64) -> bool {
    oauth["expiresAt"]
        .as_u64()
        .is_some_and(|ms| ms <= now_ms.saturating_add(EARLY_MS))
}

/// New tokens for one login file. The server retires the old refresh token as soon as it answers, so until these
/// are in the file they exist only here.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fresh {
    /// Access token the file had; a different one there means the CLI refreshed on its own.
    old_access: String,
    access: String,
    refresh: Option<String>,
    expires_at: u64,
}

/// Tokens whose file could not be written yet.
static UNSAVED: Mutex<Option<HashMap<PathBuf, Fresh>>> = Mutex::new(None);
const WRITE_ATTEMPTS: u32 = 4;

fn unsaved<T>(f: impl FnOnce(&mut HashMap<PathBuf, Fresh>) -> T) -> T {
    let mut slot = UNSAVED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(slot.get_or_insert_with(HashMap::new))
}

/// Refreshes the login in `path` (whose parsed content is `json`) and returns the new access token.
/// `None` when there is no refresh token or the server refused it (the user has to sign in again).
pub(super) async fn refresh(client: &reqwest::Client, path: &Path, json: &Value) -> Option<String> {
    let oauth = &json["claudeAiOauth"];
    let old_access = oauth["accessToken"].as_str().unwrap_or_default();
    let waiting = unsaved(|m| m.get(path).cloned()).filter(|f| f.old_access == old_access);
    if let Some(fresh) = &waiting {
        if fresh.expires_at > super::now_ms().saturating_add(EARLY_MS) {
            return save_pending(path).await;
        }
    }
    let known = waiting.and_then(|f| f.refresh);
    let refresh_token = known
        .as_deref()
        .or(oauth["refreshToken"].as_str())
        .filter(|t| !t.is_empty())?;
    let response = client
        .post(TOKEN_URL)
        .header("accept", "application/json")
        .json(&json!({
            "grant_type": "refresh_token",
            "refresh_token": refresh_token,
            "client_id": harness_config::product().claude_oauth_client_id,
        }))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body: Value = response.json().await.ok()?;
    let text = |key: &str| body[key].as_str().filter(|t| !t.is_empty());
    let expires_in = body["expires_in"].as_u64().unwrap_or(3600);
    let fresh = Fresh {
        old_access: old_access.to_owned(),
        access: text("access_token")?.to_owned(),
        refresh: text("refresh_token").map(str::to_owned).or(known),
        expires_at: super::now_ms().saturating_add(expires_in.saturating_mul(1000)),
    };
    // 修复：旧的 refresh token 此刻已经作废。先记在内存里再写文件：以前写入失败就把新令牌丢了，
    // 用户只能重新登录。
    unsaved(|m| m.insert(path.to_owned(), fresh));
    save_pending(path).await
}

/// Writes the tokens waiting for `path`, if any, and returns the access token to use. When the file cannot be
/// written they keep waiting for the next check.
pub(super) async fn save_pending(path: &Path) -> Option<String> {
    let fresh = unsaved(|m| m.get(path).cloned())?;
    for attempt in 1..=WRITE_ATTEMPTS {
        match put(path, &fresh).await {
            Ok(in_file) => {
                unsaved(|m| m.remove(path));
                return Some(in_file).filter(|t| !t.is_empty());
            }
            Err(error) if attempt == WRITE_ATTEMPTS => {
                eprintln!(
                    "harness-slint: cannot save the refreshed Claude login to {} yet: {error}",
                    path.display()
                );
            }
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(400)).await,
        }
    }
    Some(fresh.access)
}

/// Puts `fresh` into the login file and returns the access token the file has now.
async fn put(path: &Path, fresh: &Fresh) -> io::Result<String> {
    // 修复：写回前重新读取文件；若 CLI 在此期间已自行刷新，保留它写入的令牌，不覆盖。
    let bytes = tokio::fs::read(path).await?;
    let mut current: Value = serde_json::from_slice(&bytes)?;
    drop(bytes);
    let on_disk = current["claudeAiOauth"]["accessToken"]
        .as_str()
        .unwrap_or_default();
    if on_disk != fresh.old_access {
        return Ok(on_disk.to_owned());
    }
    let entry = current
        .get_mut("claudeAiOauth")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no claudeAiOauth"))?;
    entry.insert("accessToken".into(), fresh.access.clone().into());
    if let Some(next) = &fresh.refresh {
        entry.insert("refreshToken".into(), next.clone().into());
    }
    entry.insert("expiresAt".into(), fresh.expires_at.into());
    write_atomic(path, &serde_json::to_vec(&current)?).await?;
    Ok(fresh.access.clone())
}

/// Replaces a login file as a whole, so the CLI never reads a half-written one; readable by the user only.
pub(crate) async fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (path, bytes) = (path.to_string_lossy().into_owned(), bytes.to_vec());
    tokio::task::spawn_blocking(move || harness_fs::atomic_write(&path, &bytes, Some(0o600)))
        .await?
        .map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{due, save_pending, unsaved, Fresh};
    use serde_json::{json, Value};

    #[test]
    fn due_only_near_or_after_expiry() {
        let now = 1_000_000_000;
        assert!(due(&json!({ "expiresAt": now - 1 }), now));
        assert!(due(&json!({ "expiresAt": now + 60_000 }), now));
        assert!(!due(&json!({ "expiresAt": now + 3_600_000 }), now));
        assert!(!due(&json!({}), now));
    }

    fn login(access: &str) -> String {
        json!({ "claudeAiOauth": { "accessToken": access, "refreshToken": "r1", "scopes": ["a"] }, "x": 1 })
            .to_string()
    }

    /// The new refresh token used to be lost for good when the file was locked at that moment.
    #[tokio::test]
    async fn tokens_that_cannot_be_saved_wait_for_the_next_check() {
        let dir = std::env::temp_dir().join(format!("harness-claude-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".credentials.json");
        let fresh = Fresh {
            old_access: "a1".into(),
            access: "a2".into(),
            refresh: Some("r2".into()),
            expires_at: 9,
        };
        assert!(save_pending(&path).await.is_none());
        unsaved(|m| m.insert(path.clone(), fresh.clone()));
        assert_eq!(save_pending(&path).await.as_deref(), Some("a2"));
        assert!(unsaved(|m| m.contains_key(&path)));

        std::fs::write(&path, login("a1")).unwrap();
        assert_eq!(save_pending(&path).await.as_deref(), Some("a2"));
        assert!(!unsaved(|m| m.contains_key(&path)));
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            saved,
            json!({ "claudeAiOauth": { "accessToken": "a2", "refreshToken": "r2", "scopes": ["a"],
                "expiresAt": 9 }, "x": 1 })
        );

        // CLI 自己刷新过：保留它的令牌。
        std::fs::write(&path, login("cli")).unwrap();
        unsaved(|m| m.insert(path.clone(), fresh));
        assert_eq!(save_pending(&path).await.as_deref(), Some("cli"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), login("cli"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
