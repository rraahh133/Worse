//! Claude plan usage of one account: `/api/oauth/usage` with the profile's own CLI login.

use serde_json::Value;

use super::{claude_refresh, failed, now_ms, title_case, window_of, Account, Fetched, USAGE_URL};

const LOGIN_EXPIRED: &str = "Login expired; sign in to Claude Code again";

async fn usage(client: &reqwest::Client, token: &str) -> reqwest::Result<reqwest::Response> {
    client
        .get(USAGE_URL)
        .bearer_auth(token)
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("accept", "application/json")
        .send()
        .await
}

pub(super) async fn fetch_one(client: &reqwest::Client, account: Account) -> Fetched {
    let email = account_email(&account).await;
    let mut row = fetch_usage(client, account).await;
    row.email = email;
    row
}

/// Email of the Claude account (`oauthAccount.emailAddress` in the profile's `.claude.json`).
async fn account_email(account: &Account) -> String {
    for file in [account.dir.join(".claude.json")] {
        let Ok(bytes) = tokio::fs::read(&file).await else {
            continue;
        };
        let Ok(json) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if let Some(email) = json["oauthAccount"]["emailAddress"]
            .as_str()
            .map(str::trim)
            .filter(|e| !e.is_empty())
        {
            return email.to_owned();
        }
    }
    String::new()
}

async fn fetch_usage(client: &reqwest::Client, account: Account) -> Fetched {
    let path = account.dir.join(".credentials.json");
    claude_refresh::save_pending(&path).await;
    let bytes = match tokio::fs::read(&path).await {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return failed(account, super::NOT_SIGNED_IN);
        }
        Err(_) => return failed(account, "Cannot read login"),
    };
    let Ok(json) = serde_json::from_slice::<Value>(&bytes) else {
        return failed(account, "Cannot read login");
    };
    drop(bytes);
    let oauth = &json["claudeAiOauth"];
    let plan = oauth["subscriptionType"]
        .as_str()
        .map(title_case)
        .unwrap_or_default();
    let Some(mut token) = oauth["accessToken"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
    else {
        return failed(account, super::NOT_SIGNED_IN);
    };
    // 修复：闲置账号的令牌过期后一直显示 "Login expired"；像 CLI 一样用 refresh token 自动续期。
    let mut refreshed = false;
    if claude_refresh::due(oauth, now_ms()) {
        if let Some(fresh) = claude_refresh::refresh(client, &path, &json).await {
            token = fresh;
            refreshed = true;
        } else if oauth["expiresAt"].as_u64().is_some_and(|ms| ms <= now_ms()) {
            let mut row = failed(account, LOGIN_EXPIRED);
            row.plan = plan;
            return row;
        }
    }
    let mut response = usage(client, &token).await;
    if !refreshed && response.as_ref().is_ok_and(|r| r.status().as_u16() == 401) {
        if let Some(fresh) = claude_refresh::refresh(client, &path, &json).await {
            response = usage(client, &fresh).await;
        }
    }
    drop(json);
    let mut row = failed(account, "");
    row.plan = plan;
    let Ok(response) = response else {
        row.error = "Network error".into();
        return row;
    };
    let status = response.status();
    if !status.is_success() {
        row.error = if status.as_u16() == 401 {
            LOGIN_EXPIRED.into()
        } else {
            format!("Usage unavailable (HTTP {})", status.as_u16())
        };
        return row;
    }
    let Ok(body) = response.json::<Value>().await else {
        row.error = "Usage unavailable".into();
        return row;
    };
    row.five = window_of(&body["five_hour"]);
    row.week = window_of(&body["seven_day"]);
    row.opus = window_of(&body["seven_day_opus"]);
    if row.five.is_none() && row.week.is_none() {
        row.error = "Usage unavailable".into();
    }
    row
}
