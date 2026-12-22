//! Keeps an idle agy account's login alive for usage checks: when its Google access token is expired (or
//! about to be), refresh it with the account's refresh token and write it back into the account's own
//! profile login file (`agy_profile::token_path`, owned by Harness). Google refresh tokens do not rotate,
//! so a running agy keeps working. The OAuth client of the installed agy is read from its binary once (it
//! is a public installed-app client), so nothing about it is hard-coded here. Tokens are never logged.

use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Refresh this long before `expiry`, so a check never races the expiry.
const EARLY_SECS: i64 = 5 * 60;

/// (client id, client secret) candidates found in the agy binary.
static CLIENTS: OnceLock<Vec<(String, String)>> = OnceLock::new();
/// The candidate that worked last.
static GOOD: Mutex<Option<(String, String)>> = Mutex::new(None);

/// True when the token (`token` object of the login file) expires within a few minutes or already did.
pub(super) fn due(token: &Value, now_secs: i64) -> bool {
    token["expiry"]
        .as_str()
        .and_then(crate::plan_usage::parse_rfc3339)
        .is_some_and(|at| at <= now_secs + EARLY_SECS)
}

/// Refreshes the login in `path` and returns the new access token; `None` when it cannot.
pub(super) async fn refresh(client: &reqwest::Client, path: &Path) -> Option<String> {
    let bytes = tokio::fs::read(path).await.ok()?;
    let mut json: Value = serde_json::from_slice(&bytes).ok()?;
    drop(bytes);
    let nested = json.get("token").is_some();
    let token = if nested { &json["token"] } else { &json };
    let refresh_token = token["refresh_token"]
        .as_str()
        .filter(|t| !t.is_empty())?
        .to_owned();

    let clients = if let Some(list) = CLIENTS.get() {
        list.clone()
    } else {
        let found =
            tokio::task::spawn_blocking(|| agy_exe().map(|exe| scan(&exe)).unwrap_or_default())
                .await
                .unwrap_or_default();
        CLIENTS.get_or_init(|| found).clone()
    };
    let good = GOOD.lock().ok().and_then(|g| g.clone());
    let ordered = good
        .iter()
        .chain(clients.iter().filter(|c| Some(*c) != good.as_ref()));
    for (id, secret) in ordered {
        let body = form(&[
            ("client_id", id),
            ("client_secret", secret),
            ("refresh_token", &refresh_token),
            ("grant_type", "refresh_token"),
        ]);
        let Ok(response) = client
            .post(TOKEN_URL)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
        else {
            return None;
        };
        let status = response.status().as_u16();
        if status == 401 || status == 400 {
            // invalid_client（换下一个候选）或 invalid_grant（需重新登录，候选同样会失败）。
            let error = response.json::<Value>().await.ok();
            if error.as_ref().and_then(|e| e["error"].as_str()) == Some("invalid_grant") {
                return None;
            }
            continue;
        }
        if !(200..300).contains(&status) {
            return None;
        }
        let answer: Value = response.json().await.ok()?;
        let access = answer["access_token"]
            .as_str()
            .filter(|t| !t.is_empty())?
            .to_owned();
        let expires_in = answer["expires_in"].as_i64().unwrap_or(3600);
        if let Ok(mut g) = GOOD.lock() {
            *g = Some((id.clone(), secret.clone()));
        }
        let expiry =
            chrono::Utc::now() + chrono::TimeDelta::try_seconds(expires_in).unwrap_or_default();
        let target = if nested {
            json.get_mut("token")?
        } else {
            &mut json
        };
        let entry = target.as_object_mut()?;
        entry.insert("access_token".into(), access.clone().into());
        entry.insert("expires_in".into(), expires_in.into());
        entry.insert(
            "expiry".into(),
            expiry
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
                .into(),
        );
        let text = serde_json::to_vec(&json).ok()?;
        crate::plan_usage::write_atomic(path, &text).await.ok()?;
        return Some(access);
    }
    None
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// The installed agy executable: on `PATH`, else the default per-user install folder.
pub(super) fn agy_exe() -> Option<PathBuf> {
    let name = if cfg!(windows) { "agy.exe" } else { "agy" };
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|dir| dir.join(name))
        .find(|p| p.is_file());
    on_path.or_else(|| {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(local).join("agy").join("bin").join(name)).filter(|p| p.is_file())
    })
}

/// Every (client id, secret) pairing of the Google OAuth clients and secrets embedded in `exe`.
fn scan(exe: &Path) -> Vec<(String, String)> {
    const ID_TAIL: &[u8] = b".apps.googleusercontent.com";
    const SECRET_HEAD: &[u8] = b"GOCSPX-";
    const KEEP: usize = 128;
    let Ok(mut file) = std::fs::File::open(exe) else {
        return Vec::new();
    };
    let mut ids = std::collections::BTreeSet::new();
    let mut secrets = std::collections::BTreeSet::new();
    let mut buf = Vec::new();
    let mut chunk = vec![0u8; 4 << 20];
    while let Ok(n) = file.read(&mut chunk) {
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        for at in find_all(&buf, ID_TAIL) {
            let start = buf[..at]
                .iter()
                .rposition(|b| !(b.is_ascii_digit() || b.is_ascii_lowercase() || *b == b'-'))
                .map_or(0, |p| p + 1);
            // start == 0: the id may be cut at the chunk edge; the previous chunk already saw it whole.
            if start > 0 && at - start >= 20 {
                ids.insert(format!(
                    "{}.apps.googleusercontent.com",
                    String::from_utf8_lossy(&buf[start..at])
                ));
            }
        }
        for at in find_all(&buf, SECRET_HEAD) {
            let rest = &buf[at + SECRET_HEAD.len()..];
            let len = rest
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_' || **b == b'-')
                .count();
            if (20..=40).contains(&len) && len < rest.len() {
                secrets.insert(
                    String::from_utf8_lossy(&buf[at..at + SECRET_HEAD.len() + len]).into_owned(),
                );
            }
        }
        let cut = buf.len().saturating_sub(KEEP);
        buf.drain(..cut);
    }
    ids.iter()
        .flat_map(|id| secrets.iter().map(move |s| (id.clone(), s.clone())))
        .collect()
}

fn find_all(hay: &[u8], needle: &[u8]) -> Vec<usize> {
    hay.windows(needle.len())
        .enumerate()
        .filter(|(_, w)| *w == needle)
        .map(|(i, _)| i)
        .collect()
}
