//! Keeps an idle Claude Code login alive for usage checks: when the access token is expired (or about to
//! be), refresh it with the profile's own refresh token, the same OAuth grant the CLI uses, and write the
//! new tokens back into that profile's `.credentials.json`. Tokens only go into the request body and the
//! file; they are never logged.

use std::path::Path;

use serde_json::{json, Value};

const TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
/// Claude Code's public OAuth client id.
const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
/// Refresh this long before `expiresAt`, so a check never races the expiry.
const EARLY_MS: u64 = 5 * 60 * 1000;

/// True when the login in `oauth` (`claudeAiOauth`) is expired or expires within a few minutes.
pub(super) fn due(oauth: &Value, now_ms: u64) -> bool {
    oauth["expiresAt"]
        .as_u64()
        .is_some_and(|ms| ms <= now_ms.saturating_add(EARLY_MS))
}

/// Refreshes the login in `path` (whose parsed content is `json`) and returns the new access token.
/// `None` when there is no refresh token or the server refused it (the user has to sign in again).
pub(super) async fn refresh(client: &reqwest::Client, path: &Path, json: &Value) -> Option<String> {
    let oauth = &json["claudeAiOauth"];
    let refresh_token = oauth["refreshToken"].as_str().filter(|t| !t.is_empty())?;
    let old_access = oauth["accessToken"].as_str().unwrap_or_default();
    let response = client
        .post(TOKEN_URL)
        .header("accept", "application/json")
        .json(&json!({
            "grant_type": "refresh_token",
            "refresh_token": refresh_token,
            "client_id": CLIENT_ID,
        }))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body: Value = response.json().await.ok()?;
    let access = body["access_token"].as_str().filter(|t| !t.is_empty())?;
    let expires_in = body["expires_in"].as_u64().unwrap_or(3600);

    // 修复：写回前重新读取文件；若 CLI 在此期间已自行刷新，保留它写入的令牌，不覆盖。
    let bytes = tokio::fs::read(path).await.ok()?;
    let mut current: Value = serde_json::from_slice(&bytes).ok()?;
    drop(bytes);
    let on_disk = current["claudeAiOauth"]["accessToken"]
        .as_str()
        .unwrap_or_default();
    if on_disk != old_access {
        return Some(on_disk.to_owned()).filter(|t| !t.is_empty());
    }
    let entry = current.get_mut("claudeAiOauth")?.as_object_mut()?;
    entry.insert("accessToken".into(), access.into());
    if let Some(next) = body["refresh_token"].as_str().filter(|t| !t.is_empty()) {
        entry.insert("refreshToken".into(), next.into());
    }
    let expires_at = super::now_ms().saturating_add(expires_in.saturating_mul(1000));
    entry.insert("expiresAt".into(), expires_at.into());
    let text = serde_json::to_vec(&current).ok()?;
    write_atomic(path, &text).await.ok()?;
    Some(access.to_owned())
}

/// Writes `bytes` next to `path` and renames it over, so the CLI never reads a half-written login.
pub(crate) async fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".harness-tmp");
    let tmp = std::path::PathBuf::from(tmp);
    tokio::fs::write(&tmp, bytes).await?;
    if let Err(error) = tokio::fs::rename(&tmp, path).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::due;
    use serde_json::json;

    #[test]
    fn due_only_near_or_after_expiry() {
        let now = 1_000_000_000;
        assert!(due(&json!({ "expiresAt": now - 1 }), now));
        assert!(due(&json!({ "expiresAt": now + 60_000 }), now));
        assert!(!due(&json!({ "expiresAt": now + 3_600_000 }), now));
        assert!(!due(&json!({}), now));
    }
}
