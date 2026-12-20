//! Extra Claude Code and Codex accounts as agent profiles (phase-9-parity.md §9.6).
//!
//! Owner: the hub owns `<home>/accounts.json` and `<home>/accounts/<id>/`. Each account is an extra agent that runs
//! the base adapter (`claude-code` with `CLAUDE_CONFIG_DIR`, `codex` with `CODEX_HOME`) pointing at its profile,
//! so quota and failover work per account with the existing machinery. Credentials are never opened: the login
//! happens inside the CLI and "signed in" is the existence of its login file (`.credentials.json`, `auth.json`).
//! The Default Claude account has its own Harness profile; the Default Codex account is the user's own
//! `CODEX_HOME` (`~/.codex`), which `codex login` signs in.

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
/// Env var Codex reads its home (login, config) from.
pub const CODEX_HOME_ENV: &str = "CODEX_HOME";
const BASE_CLAUDE: &str = "claude-code";
const BASE_CODEX: &str = "codex";
const LABEL_MAX: usize = 40;
const SLUG_MAX: usize = 24;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct AccountsFile {
    #[serde(default)]
    pub claude: Vec<AccountEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub codex: Vec<AccountEntry>,
    /// `OpenCode` accounts ([`crate::opencode_accounts`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opencode: Vec<AccountEntry>,
}

/// The agent CLIs that have accounts: base agent id, profile env var and kind.
#[derive(Clone, Copy)]
struct Flavor {
    base: &'static str,
    env: &'static str,
    kind: AgentKind,
}

const CLAUDE: Flavor = Flavor {
    base: BASE_CLAUDE,
    env: CLAUDE_CONFIG_ENV,
    kind: AgentKind::ClaudeCode,
};
const CODEX: Flavor = Flavor {
    base: BASE_CODEX,
    env: CODEX_HOME_ENV,
    kind: AgentKind::Codex,
};

fn flavor_of(base: &str) -> Option<Flavor> {
    [CLAUDE, CODEX].into_iter().find(|f| f.base == base)
}

impl AccountsFile {
    fn entries_mut(&mut self, flavor: Flavor) -> &mut Vec<AccountEntry> {
        if flavor.base == BASE_CODEX {
            &mut self.codex
        } else {
            &mut self.claude
        }
    }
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
    add_agents(config, CLAUDE, &base, file.claude).await;
    // 新功能：Codex 也支持多账号（每个账号一个 CODEX_HOME），额度用完时按顺序切换，和 Claude 一样。
    if let Some(codex) = config
        .agents
        .iter()
        .find(|a| a.id.as_str() == BASE_CODEX)
        .cloned()
    {
        add_agents(config, CODEX, &codex, file.codex).await;
    }
}

/// Adds one agent per account of `flavor`, cloned from `base` with the account's profile, after the last agent
/// of the same kind in the default order.
async fn add_agents(
    config: &mut HubConfig,
    flavor: Flavor,
    base: &AgentSpec,
    entries: Vec<AccountEntry>,
) {
    for entry in entries {
        let id = AgentId::new(entry.id.clone());
        if config.agents.iter().any(|a| a.id == id) {
            continue;
        }
        let dir = profile_dir(&config.home, &entry.id);
        prepare_profile(&dir).await;
        let mut spec: AgentSpec = base.clone();
        spec.id = id.clone();
        spec.display_name = format!("{} · {}", base.display_name, entry.label);
        spec.env.retain(|(k, _)| k != flavor.env);
        spec.env
            .push((flavor.env.into(), dir.to_string_lossy().into_owned()));
        config.agent_kinds.insert(id.clone(), flavor.kind);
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
            .rposition(|a| {
                a.as_str() == flavor.base || config.agent_kinds.get(a) == Some(&flavor.kind)
            })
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

async fn auth_of(
    probe: &crate::config::SharedAuthProbe,
    home: &Path,
    flavor: Flavor,
    dir: &Path,
) -> AuthPresence {
    let Some(mut paths) = ConfigPaths::from_env(home, None).ok() else {
        return AuthPresence::Unknown;
    };
    if flavor.base == BASE_CODEX {
        paths.codex_home = dir.to_path_buf();
    } else {
        paths.claude_json = dir.join(".claude.json");
        paths.claude_dir = dir.to_path_buf();
    }
    match probe.0.probe(flavor.kind, &paths).await {
        AuthState::Present => AuthPresence::Present,
        AuthState::Absent => AuthPresence::Absent,
        AuthState::Unknown => AuthPresence::Unknown,
    }
}

/// Login presence of an agent whose spec sets `CLAUDE_CONFIG_DIR` / `CODEX_HOME` (account agents), else `None`.
pub(crate) async fn auth_for_spec(config: &HubConfig, spec: &AgentSpec) -> Option<AuthPresence> {
    let (flavor, dir) = [CLAUDE, CODEX].into_iter().find_map(|f| {
        spec.env
            .iter()
            .find(|(k, _)| k == f.env)
            .map(|(_, dir)| (f, dir.clone()))
    })?;
    Some(auth_of(&config.auth_probe, &config.home, flavor, Path::new(&dir)).await)
}

/// The Default Codex account's folder: the user's own `CODEX_HOME` (`~/.codex`).
fn codex_default_dir(home: &Path) -> PathBuf {
    ConfigPaths::from_env(home, None).map_or_else(|_| home.join(".codex"), |p| p.codex_home)
}

pub(crate) async fn list(
    config: &HubConfig,
    loaded: &(dyn Fn(&AgentId) -> bool + Sync),
) -> Result<Vec<AccountInfo>, ApiError> {
    let file = load(&config.home).await?;
    let mut out = Vec::with_capacity(file.claude.len() + file.codex.len() + 2);
    // The built-in agents' own profiles, listed first so they can be signed in like any account.
    let default = |id: &str| AccountEntry {
        id: id.into(),
        label: "Default".into(),
    };
    out.push(info(config, CLAUDE, default(BASE_CLAUDE), loaded).await);
    for entry in file.claude {
        out.push(info(config, CLAUDE, entry, loaded).await);
    }
    if config.agents.iter().any(|a| a.id.as_str() == BASE_CODEX) {
        out.push(info(config, CODEX, default(BASE_CODEX), loaded).await);
        for entry in file.codex {
            out.push(info(config, CODEX, entry, loaded).await);
        }
    }
    out.extend(crate::opencode_accounts::list(config, file.opencode, loaded).await);
    Ok(out)
}

async fn info(
    config: &HubConfig,
    flavor: Flavor,
    entry: AccountEntry,
    loaded: &(dyn Fn(&AgentId) -> bool + Sync),
) -> AccountInfo {
    let id = AgentId::new(entry.id.clone());
    let dir = if entry.id == BASE_CODEX {
        codex_default_dir(&config.home)
    } else {
        profile_dir(&config.home, &entry.id)
    };
    AccountInfo {
        loaded: loaded(&id),
        auth: auth_of(&config.auth_probe, &config.home, flavor, &dir).await,
        profile_dir: dir.to_string_lossy().into_owned(),
        base: AgentId::new(flavor.base),
        label: entry.label,
        id,
    }
}

pub(crate) async fn add(
    config: &HubConfig,
    request: AddAccount,
    loaded: &(dyn Fn(&AgentId) -> bool + Sync),
) -> Result<AccountInfo, ApiError> {
    let opencode = request.base.as_str() == crate::opencode_accounts::BASE_OPENCODE;
    let flavor = flavor_of(request.base.as_str());
    if flavor.is_none() && !opencode {
        return Err(ApiError::InvalidArgument(format!(
            "accounts are only supported for {BASE_CLAUDE}, {BASE_CODEX} and opencode"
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
        file.claude
            .iter()
            .chain(&file.codex)
            .chain(&file.opencode)
            .any(|e| e.id == id)
            || config.agents.iter().any(|a| a.id.as_str() == id)
    };
    let stem = format!("{}-{}", request.base, slug(&label));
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
    match flavor {
        Some(flavor) => file.entries_mut(flavor).push(entry.clone()),
        None => file.opencode.push(entry.clone()),
    }
    save(&config.home, &file).await?;
    let dir = profile_dir(&config.home, &id);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| ApiError::Storage(format!("{}: {e}", dir.display())))?;
    match flavor {
        Some(flavor) => Ok(info(config, flavor, entry, loaded).await),
        None => Ok(crate::opencode_accounts::added(&dir, request.base, entry)),
    }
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
    if id.as_str() == crate::opencode_accounts::BASE_OPENCODE {
        return Err(ApiError::InvalidArgument(
            "the Default OpenCode account is OpenCode's own login; sign out with its Sign out console".into(),
        ));
    }
    if id.as_str() == BASE_CODEX {
        // Default Codex 账号是用户自己的 ~/.codex 登录，Harness 不删除它。
        return Err(ApiError::InvalidArgument(
            "the Default Codex account is your own Codex login; sign out with `codex logout`"
                .into(),
        ));
    }
    let mut file = load(&config.home).await?;
    let count = |f: &AccountsFile| f.claude.len() + f.codex.len() + f.opencode.len();
    let before = count(&file);
    file.claude.retain(|e| e.id != id.as_str());
    file.codex.retain(|e| e.id != id.as_str());
    file.opencode.retain(|e| e.id != id.as_str());
    if count(&file) == before {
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
