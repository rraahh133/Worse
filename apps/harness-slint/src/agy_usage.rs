//! Antigravity (agy) plan quota for the usage popover: reads each Harness agy account's login file (refreshing an expiring token, see `refresh`)
//! (`harness_agent_hub::agy_profile`), asks Cloud Code for the project and per-model quota, and groups models
//! by family. The user's own agy login is never read. The access token only goes into the `Authorization`
//! header; it is never logged or stored.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use harness_agent_hub::agy_profile;
use serde_json::{json, Value};

use crate::plan_usage::{parse_rfc3339, resets_in, Fetched};

const PROD: &str = "https://cloudcode-pa.googleapis.com/v1internal";
/// agy itself talks to the daily host; its quota summary is the one that moves with real use.
const DAILY: &str = "https://daily-cloudcode-pa.googleapis.com/v1internal";
/// The agy CLI identity. Cloud Code only lists the Gemini 4 Argon tiers for the CLI flavour.
const CLI_VERSION: &str = "1.5.9";
const CLI_BUILD: &str = "1021519450";

mod bars;
mod refresh;
use bars::{group, summary_bars};

const EXPIRED: &str = "Login expired; sign in to agy again";

pub(crate) const AGY_ID: &str = "agy";

/// One saved agy account (from the hub's account list).
#[derive(Clone, Debug)]
pub(crate) struct AgySlot {
    pub id: String,
    pub name: String,
    pub active: bool,
}

/// A bar before display: (label, used %, reset unix time).
pub(super) type RawBar = (String, f32, Option<i64>);

/// Last successful quota per account id: (plan, bars, fetched at). Only numbers, no tokens.
type Snapshot = (String, Vec<RawBar>, i64);

static LAST: Mutex<Option<HashMap<String, Snapshot>>> = Mutex::new(None);

fn os_arch() -> (&'static str, &'static str) {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    };
    (os, arch)
}

// 修复：旧的 IDE 风格 UA（antigravity/1.11.3 windows/amd64）拿不到 Gemini 4 Argon 分组，改用 agy CLI 的真实标识。
fn user_agent() -> String {
    let (os, arch) = os_arch();
    format!(
        "antigravity/cli/{CLI_VERSION} (aidev_client; os_type={os}; arch={arch}; cl={CLI_BUILD}; auth_method=consumer)"
    )
}

/// Cloud Code client platform enum for `loadCodeAssist` metadata.
fn platform_enum() -> u8 {
    match os_arch() {
        ("darwin", "amd64") => 1,
        ("darwin", "arm64") => 2,
        ("linux", "amd64") => 3,
        ("linux", "arm64") => 4,
        ("windows", "amd64") => 5,
        _ => 0,
    }
}

fn row(id: &str, label: &str, error: &str) -> Fetched {
    Fetched {
        id: id.into(),
        account_id: None,
        label: label.into(),
        plan: String::new(),
        email: String::new(),
        error: error.to_owned(),
        five: None,
        week: None,
        opus: None,
        reset_count: None,
        reset_eligible: false,
        labels: Default::default(),
        summary: String::new(),
        bars: Vec::new(),
    }
}

/// The login JSON agy wrote into account `id`'s profile; `None` when there is none.
// 修复：agy 账号改为独立 profile 后，登录在 profile 的文件里，不再在凭据管理器里。
fn read_login(id: &str) -> Option<Value> {
    let home = crate::startup::harness_home();
    let bytes = std::fs::read(agy_profile::token_path(&home, id)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn read_token(id: &str) -> Result<Option<String>, String> {
    let Some(json) = read_login(id) else {
        return Err(crate::plan_usage::NOT_SIGNED_IN.into());
    };
    // The file holds the same JSON agy keeps in the credential store (`token` + `id_token_email`).
    let token = if json.get("token").is_some() {
        &json["token"]
    } else {
        &json
    };
    let expired = token["expiry"]
        .as_str()
        .and_then(parse_rfc3339)
        .is_some_and(|at| at <= now_secs());
    if expired {
        return Err(EXPIRED.into());
    }
    token["access_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map(|t| Some(t.to_owned()))
        .ok_or_else(|| crate::plan_usage::NOT_SIGNED_IN.into())
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

async fn post(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    method: &str,
    body: &Value,
) -> Result<Value, String> {
    let response = client
        .post(format!("{base}:{method}"))
        .bearer_auth(token)
        .header("user-agent", user_agent())
        .header("x-client-name", "antigravity")
        .header("x-client-version", CLI_VERSION)
        .json(body)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|_| "Network error".to_owned())?;
    let status = response.status();
    if !status.is_success() {
        return Err(if status.as_u16() == 401 {
            EXPIRED.into()
        } else {
            format!("Usage unavailable (HTTP {})", status.as_u16())
        });
    }
    response
        .json::<Value>()
        .await
        .map_err(|_| "Usage unavailable".to_owned())
}

/// Failure rows when the shared HTTP client cannot be created.
pub(crate) fn unavailable_rows(slots: &[AgySlot], error: &str) -> Vec<Fetched> {
    if slots.is_empty() {
        return vec![row(AGY_ID, "Antigravity", error)];
    }
    slots
        .iter()
        .map(|slot| {
            let id = format!("{AGY_ID}:{}", slot.id);
            let label = format!("Antigravity · {}", slot.name);
            row(&id, &label, error)
        })
        .collect()
}

/// One row per Harness agy account that is signed in (its own profile's login file).
pub(crate) async fn fetch(client: &reqwest::Client, slots: &[AgySlot]) -> Vec<Fetched> {
    let mut out = Vec::new();
    for slot in slots.iter().filter(|s| read_login(&s.id).is_some()) {
        let id = format!("{AGY_ID}:{}", slot.id);
        let label = format!("Antigravity · {}", slot.name);
        out.push(fetch_one(client, &slot.id, &id, &label).await);
    }
    out
}

async fn fetch_one(client: &reqwest::Client, account: &str, id: &str, label: &str) -> Fetched {
    let mut out = fetch_quota(client, account, id, label).await;
    out.email = login_email(account);
    out
}

/// Google account email of an account's agy login (`id_token_email`); empty when unknown.
fn login_email(account: &str) -> String {
    read_login(account)
        .and_then(|json| {
            json["id_token_email"]
                .as_str()
                .map(str::trim)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

async fn fetch_quota(client: &reqwest::Client, target: &str, id: &str, label: &str) -> Fetched {
    match quota(client, target).await {
        Ok((plan, bars)) => {
            if let Ok(mut last) = LAST.lock() {
                last.get_or_insert_with(HashMap::new)
                    .insert(id.to_owned(), (plan.clone(), bars.clone(), now_secs()));
            }
            shown(id, label, plan, &bars, None)
        }
        // 修复：未使用的账号令牌约 1 小时后过期；显示该账号最后一次读到的额度，而不是只显示错误。
        Err(error) => {
            let cached = LAST
                .lock()
                .ok()
                .and_then(|last| last.as_ref()?.get(id).cloned());
            if let Some((plan, bars, at)) = cached {
                shown(id, label, plan, &bars, Some(at))
            } else {
                let mut out = row(id, label, &error);
                if error.starts_with("Login expired") {
                    out.error = "Login expired; sign in to this account again".into();
                }
                out
            }
        }
    }
}

/// Display row; `s_of` marks numbers remembered from an earlier check. A passed reset reads as unused.
fn shown(id: &str, label: &str, plan: String, bars: &[RawBar], as_of: Option<i64>) -> Fetched {
    let now = now_secs();
    let mut out = row(id, label, "");
    out.plan = plan;
    out.bars = bars
        .iter()
        .map(|(name, used, reset)| match reset {
            Some(at) if *at <= now => (name.clone(), 0.0, String::new()),
            Some(at) => (name.clone(), *used, resets_in(*at)),
            None => (name.clone(), *used, String::new()),
        })
        .collect();
    let mut top: Vec<&(String, f32, String)> = out.bars.iter().collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    out.summary = top
        .iter()
        .take(2)
        .map(|(name, used, _)| format!("{name} {used:.0}%"))
        .collect::<Vec<_>>()
        .join(" · ");
    if let Some(at) = as_of {
        let minutes = (now - at).max(0) / 60;
        let ago = if minutes < 60 {
            format!("{minutes}m")
        } else {
            format!("{}h", minutes / 60)
        };
        out.summary = format!("{} (as of {ago} ago)", out.summary);
    }
    if out.bars.is_empty() {
        out.error = "Usage unavailable".into();
    }
    out
}

fn login_path(id: &str) -> std::path::PathBuf {
    agy_profile::token_path(&crate::startup::harness_home(), id)
}

/// A usable access token of account `id`.
// 修复：闲置账号约 1 小时后令牌过期，一直显示 "Login expired"；到期前用 refresh token 自动续期。
async fn fresh_token(client: &reqwest::Client, id: &str) -> Result<String, String> {
    let due = read_login(id).is_some_and(|login| {
        let token = if login.get("token").is_some() {
            &login["token"]
        } else {
            &login
        };
        refresh::due(token, now_secs())
    });
    if due {
        if let Some(token) = refresh::refresh(client, &login_path(id)).await {
            return Ok(token);
        }
    }
    read_token(id)?.ok_or_else(|| crate::plan_usage::NOT_SIGNED_IN.to_owned())
}

/// Plan name and bars of the login in `target`.
async fn quota(client: &reqwest::Client, target: &str) -> Result<(String, Vec<RawBar>), String> {
    let mut token = fresh_token(client, target).await?;
    // 修复：metadata 改为 agy 实际发送的枚举数值（ideType 9 = ANTIGRAVITY，pluginType 2 = GEMINI）。
    let meta = json!({"metadata": {"ideType": 9, "platform": platform_enum(), "pluginType": 2}});
    let load = match post(client, PROD, &token, "loadCodeAssist", &meta).await {
        // 令牌被提前吊销：刷新一次再试。
        Err(error) if error == EXPIRED => {
            token = refresh::refresh(client, &login_path(target))
                .await
                .ok_or(error)?;
            post(client, PROD, &token, "loadCodeAssist", &meta).await?
        }
        other => other?,
    };
    let plan = ["paidTier", "currentTier"]
        .iter()
        .find_map(|k| load[*k]["name"].as_str().filter(|n| !n.is_empty()))
        .unwrap_or_default()
        .to_owned();
    let project = match &load["cloudaicompanionProject"] {
        Value::String(s) => s.clone(),
        v => v["id"].as_str().unwrap_or_default().to_owned(),
    };
    let body = json!({"project": project});
    // 修复：额度先读 daily 主机（agy 的对话走这里，PROD 的数字一直停在 0%），失败再退回 PROD。
    let summary = post_either(client, &token, "retrieveUserQuotaSummary", &body).await;
    let mut bars = summary.as_ref().map(summary_bars).unwrap_or_default();
    let has = |bars: &[RawBar], word: &str| bars.iter().any(|(l, _, _)| l.contains(word));
    let no_gemini = !bars
        .iter()
        .any(|(l, _, _)| l.starts_with("Gemini") && !l.contains("Argon"));
    if no_gemini || !has(&bars, "Argon") {
        if let Some(models) = post_either(client, &token, "fetchAvailableModels", &body).await {
            let groups = group(&models["models"]);
            if no_gemini {
                if let Some((used, reset)) = groups[0] {
                    bars.push(("Gemini · 5-hour".into(), used, reset));
                }
            }
            if !has(&bars, "Argon") {
                if let Some((used, reset)) = groups[3] {
                    bars.push(("Gemini 4 Argon".into(), used, reset));
                }
            }
        }
    }
    Ok((plan, bars))
}

/// `method` on the daily host, then on PROD when daily fails.
async fn post_either(
    client: &reqwest::Client,
    token: &str,
    method: &str,
    body: &Value,
) -> Option<Value> {
    match post(client, DAILY, token, method, body).await {
        Ok(v) => Some(v),
        Err(_) => post(client, PROD, token, method, body).await.ok(),
    }
}

#[cfg(test)]
mod tests;
