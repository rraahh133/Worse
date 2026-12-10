//! Extra Claude Code accounts as agent profiles (phase-9-parity.md §9.6).
//!
//! Owner: the hub owns `<home>/accounts.json` and `<home>/accounts/<id>/`. Each account is an extra agent that runs
//! the `claude-code` adapter with `CLAUDE_CONFIG_DIR` pointing at its profile, so quota and failover work per
//! account with the existing machinery. Credentials are never opened: the login happens inside the CLI and
//! "signed in" is the existence of `.credentials.json`.

use std::path::{Path, PathBuf};

use harness_agent_config::{AgentKind, AuthState, ConfigPaths};
use harness_core_api::{AccountInfo, AddAccount, AgentId, ApiError, AuthPresence};
use serde::{Deserialize, Serialize};

use crate::agents::AgentSpec;
use crate::config::HubConfig;

/// File name of the account list inside the Harness home.
pub const ACCOUNTS_FILE: &str = "accounts.json";
/// Directory holding one profile per account.
pub const ACCOUNTS_DIR: &str = "accounts";
/// Env var Claude Code reads its config dir from.
pub const CLAUDE_CONFIG_ENV: &str = "CLAUDE_CONFIG_DIR";
const BASE_CLAUDE: &str = "claude-code";
const LABEL_MAX: usize = 40;
const SLUG_MAX: usize = 24;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct AccountsFile {
    #[serde(default)]
    pub claude: Vec<AccountEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AccountEntry {
    pub id: String,
    pub label: String,
}

pub(crate) fn profile_dir(home: &Path, id: &str) -> PathBuf {
    home.join(ACCOUNTS_DIR).join(id)
}

pub(crate) async fn load(home: &Path) -> Result<AccountsFile, ApiError> {
    let path = home.join(ACCOUNTS_FILE);
    match tokio::fs::read(&path).await {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| ApiError::Storage(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AccountsFile::default()),
        Err(e) => Err(ApiError::Storage(format!("{}: {e}", path.display()))),
    }
}

async fn save(home: &Path, file: &AccountsFile) -> Result<(), ApiError> {
    let path = home.join(ACCOUNTS_FILE);
    let tmp = home.join(format!("{ACCOUNTS_FILE}.tmp"));
    let bytes = serde_json::to_vec_pretty(file).map_err(|e| ApiError::Internal(e.to_string()))?;
    let storage = |e: std::io::Error| ApiError::Storage(format!("{}: {e}", path.display()));
    tokio::fs::create_dir_all(home).await.map_err(storage)?;
    tokio::fs::write(&tmp, bytes).await.map_err(storage)?;
    tokio::fs::rename(&tmp, &path).await.map_err(storage)
}

fn slug(label: &str) -> String {
    let mut out = String::new();
    for c in label.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= SLUG_MAX {
            break;
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() {
        "account".into()
    } else {
        out
    }
}

/// Adds the accounts of `<home>/accounts.json` to the agents (after the last Claude Code entry of the default
/// order) and refreshes their profiles. A broken file is logged and skipped: the main agents must still start.
pub(crate) async fn apply(config: &mut HubConfig) {
    let file = match load(&config.home).await {
        Ok(file) => file,
        Err(error) => {
            // Still isolate the built-in agent below; only the extra accounts are skipped.
            tracing::warn!(%error, "accounts.json ignored");
            AccountsFile::default()
        }
    };
    // 修复：内置 Claude Code 原来用通用的 ~/.claude 登录，和 Harness 账号撞在一起（切换后还是同一个账号）。
    // 现在它也有自己的 Harness profile（Default 账号），Harness 不再读取通用登录。
    let home = config.home.clone();
    let Some(base) = config
        .agents
        .iter_mut()
        .find(|a| a.id.as_str() == BASE_CLAUDE)
    else {
        tracing::warn!("accounts.json: no claude-code agent to base accounts on");
        return;
    };
    let default_dir = profile_dir(&home, BASE_CLAUDE);
    prepare_profile(&default_dir).await;
    base.env.retain(|(k, _)| k != CLAUDE_CONFIG_ENV);
    base.env.push((
        CLAUDE_CONFIG_ENV.into(),
        default_dir.to_string_lossy().into_owned(),
    ));
    let base = base.clone();
    for entry in file.claude {
        let id = AgentId::new(entry.id.clone());
        if config.agents.iter().any(|a| a.id == id) {
            continue;
        }
        let dir = profile_dir(&config.home, &entry.id);
        prepare_profile(&dir).await;
        let mut spec: AgentSpec = base.clone();
        spec.id = id.clone();
        spec.display_name = format!("{} · {}", base.display_name, entry.label);
        spec.env.retain(|(k, _)| k != CLAUDE_CONFIG_ENV);
        spec.env
            .push((CLAUDE_CONFIG_ENV.into(), dir.to_string_lossy().into_owned()));
        config.agent_kinds.insert(id.clone(), AgentKind::ClaudeCode);
        // 修复：默认 effort/model/mode 只存在 claude-code 下，额外账号（如 Main）没有自己的设置，子代理就用了
        // CLI 自带的 xhigh；账号没有自己的默认值时沿用 Claude Code 的。
        if !config.agent_defaults.contains_key(&id) {
            if let Some(defaults) = config.agent_defaults.get(&base.id).cloned() {
                config.agent_defaults.insert(id.clone(), defaults);
            }
        }
        let position = config
            .default_fallback_order
            .iter()
            .rposition(|a| is_claude(config, a))
            .map_or(config.default_fallback_order.len(), |i| i + 1);
        config.default_fallback_order.insert(position, id);
        config.agents.push(spec);
    }
}

pub(crate) fn is_claude(config: &HubConfig, agent: &AgentId) -> bool {
    agent.as_str() == BASE_CLAUDE || config.agent_kinds.get(agent) == Some(&AgentKind::ClaudeCode)
}

/// Creates an empty profile folder. Nothing is linked or copied from the universal `~/.claude`: Harness
/// profiles are their own ecosystem (memory `own-account-ecosystem`).
pub(crate) async fn prepare_profile(profile: &Path) {
    if let Err(error) = tokio::fs::create_dir_all(profile).await {
        tracing::warn!(%error, profile = %profile.display(), "account profile not created");
    }
}

async fn auth_of(probe: &crate::config::SharedAuthProbe, home: &Path, dir: &Path) -> AuthPresence {
    let Some(mut paths) = ConfigPaths::from_env(home, None).ok() else {
        return AuthPresence::Unknown;
    };
    paths.claude_json = dir.join(".claude.json");
    paths.claude_dir = dir.to_path_buf();
    match probe.0.probe(AgentKind::ClaudeCode, &paths).await {
        AuthState::Present => AuthPresence::Present,
        AuthState::Absent => AuthPresence::Absent,
        AuthState::Unknown => AuthPresence::Unknown,
    }
}

/// Login presence of an agent whose spec sets `CLAUDE_CONFIG_DIR` (account agents), else `None`.
pub(crate) async fn auth_for_spec(config: &HubConfig, spec: &AgentSpec) -> Option<AuthPresence> {
    let (_, dir) = spec.env.iter().find(|(k, _)| k == CLAUDE_CONFIG_ENV)?;
    Some(auth_of(&config.auth_probe, &config.home, Path::new(dir)).await)
}

pub(crate) async fn list(
    config: &HubConfig,
    loaded: &(dyn Fn(&AgentId) -> bool + Sync),
) -> Result<Vec<AccountInfo>, ApiError> {
    let file = load(&config.home).await?;
    let mut out = Vec::with_capacity(file.claude.len() + 1);
    // The built-in Claude Code agent's own profile, listed first so it can be signed in like any account.
    let default = AccountEntry {
        id: BASE_CLAUDE.into(),
        label: "Default".into(),
    };
    out.push(info(config, default, loaded).await);
    for entry in file.claude {
        out.push(info(config, entry, loaded).await);
    }
    Ok(out)
}

async fn info(
    config: &HubConfig,
    entry: AccountEntry,
    loaded: &(dyn Fn(&AgentId) -> bool + Sync),
) -> AccountInfo {
    let id = AgentId::new(entry.id.clone());
    let dir = profile_dir(&config.home, &entry.id);
    AccountInfo {
        loaded: loaded(&id),
        auth: auth_of(&config.auth_probe, &config.home, &dir).await,
        profile_dir: dir.to_string_lossy().into_owned(),
        base: AgentId::new(BASE_CLAUDE),
        label: entry.label,
        id,
    }
}

pub(crate) async fn add(
    config: &HubConfig,
    request: AddAccount,
    loaded: &(dyn Fn(&AgentId) -> bool + Sync),
) -> Result<AccountInfo, ApiError> {
    if request.base.as_str() != BASE_CLAUDE {
        return Err(ApiError::InvalidArgument(format!(
            "accounts are only supported for {BASE_CLAUDE}"
        )));
    }
    let label = request.label.trim().to_owned();
    if label.is_empty() || label.chars().count() > LABEL_MAX {
        return Err(ApiError::InvalidArgument(format!(
            "label must be 1-{LABEL_MAX} characters"
        )));
    }
    let mut file = load(&config.home).await?;
    let taken = |id: &str| {
        file.claude.iter().any(|e| e.id == id) || config.agents.iter().any(|a| a.id.as_str() == id)
    };
    let stem = format!("{BASE_CLAUDE}-{}", slug(&label));
    let mut id = stem.clone();
    let mut n = 2;
    while taken(&id) {
        id = format!("{stem}-{n}");
        n += 1;
    }
    let entry = AccountEntry {
        id: id.clone(),
        label,
    };
    file.claude.push(entry.clone());
    save(&config.home, &file).await?;
    let dir = profile_dir(&config.home, &id);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| ApiError::Storage(format!("{}: {e}", dir.display())))?;
    Ok(info(config, entry, loaded).await)
}

/// Removes an account and deletes its profile (login, history). The Default account stays (it is the
/// built-in agent's profile): removing it only signs it out. The caller stops the account's process first.
// 修复：原来删除账号只删列表项，profile 里的登录（.credentials.json）留在磁盘上；Default 账号也无法登出。
pub(crate) async fn remove(config: &HubConfig, id: &AgentId) -> Result<(), ApiError> {
    let dir = profile_dir(&config.home, id.as_str());
    if id.as_str() == BASE_CLAUDE {
        return match tokio::fs::remove_file(dir.join(".credentials.json")).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(ApiError::Storage(format!("sign out: {e}"))),
        };
    }
    let mut file = load(&config.home).await?;
    let before = file.claude.len();
    file.claude.retain(|e| e.id != id.as_str());
    if file.claude.len() == before {
        return Err(ApiError::NotFound(format!("account {id}")));
    }
    save(&config.home, &file).await?;
    if let Err(error) = tokio::fs::remove_dir_all(&dir).await {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(%error, profile = %dir.display(), "account profile not deleted");
        }
    }
    Ok(())
}
