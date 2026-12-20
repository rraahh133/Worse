//! Extra `OpenCode` accounts as agent profiles, like the Claude and Codex accounts of [`crate::accounts`].
//!
//! `OpenCode` keeps its logins in `$XDG_DATA_HOME/opencode/opencode.db` and its config in
//! `$XDG_CONFIG_HOME/opencode/`. Each extra account runs the installed `opencode` agent (Agent Store) with those
//! folders pointed at `<home>/accounts/<id>/{data,config,state}`, so it has its own logins and joins the
//! failover order as its own agent. The Default account is `OpenCode`'s own folders. Credentials are never
//! opened: "signed in" comes from `opencode auth list` (provider names only, never `auth export`).

use std::path::Path;
use std::time::Duration;

use harness_core_api::{AccountInfo, AgentId, AuthPresence};

use crate::accounts::{prepare_profile, profile_dir, AccountEntry};
use crate::agents::AgentSpec;
use crate::config::HubConfig;

/// Agent id of the Agent Store `OpenCode` install the accounts are based on.
pub(crate) const BASE_OPENCODE: &str = "opencode";
const LIST_TIMEOUT: Duration = Duration::from_secs(15);
/// XDG folders `OpenCode` reads, with the profile subfolder each one points at.
const XDG: [(&str, &str); 3] = [
    ("XDG_DATA_HOME", "data"),
    ("XDG_CONFIG_HOME", "config"),
    ("XDG_STATE_HOME", "state"),
];

fn base_spec(config: &HubConfig) -> Option<&AgentSpec> {
    config
        .agents
        .iter()
        .find(|a| a.id.as_str() == BASE_OPENCODE)
}

/// The profile env of account `id`.
pub(crate) fn profile_env(home: &Path, id: &str) -> Vec<(String, String)> {
    let dir = profile_dir(home, id);
    XDG.iter()
        .map(|(key, sub)| ((*key).into(), dir.join(sub).to_string_lossy().into_owned()))
        .collect()
}

fn family(agent: &AgentId) -> bool {
    agent.as_str() == BASE_OPENCODE || agent.as_str().starts_with("opencode-")
}

/// Adds one agent per `OpenCode` account (after the last `OpenCode` agent of the default order, else at its end).
/// Runs after the Agent Store install: without an installed `opencode` there is nothing to base them on.
pub(crate) async fn apply(config: &mut HubConfig, entries: Vec<AccountEntry>) {
    if entries.is_empty() {
        return;
    }
    let Some(base) = base_spec(config).cloned() else {
        tracing::warn!("accounts.json: OpenCode accounts need the opencode agent (Agent Store)");
        return;
    };
    for entry in entries {
        let id = AgentId::new(entry.id.clone());
        if config.agents.iter().any(|a| a.id == id) {
            continue;
        }
        let env = profile_env(&config.home, &entry.id);
        for (_, dir) in &env {
            prepare_profile(Path::new(dir)).await;
        }
        let mut spec = base.clone();
        spec.id = id.clone();
        spec.display_name = format!("{} · {}", base.display_name, entry.label);
        spec.env.retain(|(k, _)| !XDG.iter().any(|(x, _)| x == k));
        spec.env.extend(env);
        if !config.agent_defaults.contains_key(&id) {
            if let Some(defaults) = config.agent_defaults.get(&base.id).cloned() {
                config.agent_defaults.insert(id.clone(), defaults);
            }
        }
        let position = config
            .default_fallback_order
            .iter()
            .rposition(family)
            .map_or(config.default_fallback_order.len(), |i| i + 1);
        config.default_fallback_order.insert(position, id);
        config.agents.push(spec);
    }
}

/// Login presence from `opencode auth list` run with `env` (an account's profile, empty for Default).
async fn auth(program: &str, env: &[(String, String)]) -> AuthPresence {
    let Some(program) = crate::agents::resolve_program(program) else {
        return AuthPresence::Unknown;
    };
    let mut command = tokio::process::Command::new(program);
    command
        .args(["auth", "list"])
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let Ok(Ok(output)) = tokio::time::timeout(LIST_TIMEOUT, command.output()).await else {
        return AuthPresence::Unknown;
    };
    let text = String::from_utf8_lossy(&output.stdout).to_lowercase();
    if text.contains("no authenticated") {
        AuthPresence::Absent
    } else if output.status.success() && !text.trim().is_empty() {
        AuthPresence::Present
    } else {
        AuthPresence::Unknown
    }
}

/// The view of a just added account: not loaded yet (the reload comes after the reply) and not signed in.
pub(crate) fn added(dir: &Path, base: AgentId, entry: AccountEntry) -> AccountInfo {
    AccountInfo {
        loaded: false,
        auth: AuthPresence::Absent,
        profile_dir: dir.to_string_lossy().into_owned(),
        base,
        label: entry.label,
        id: AgentId::new(entry.id),
    }
}

/// The Default `OpenCode` account and the extra ones, or nothing when `opencode` is not installed.
pub(crate) async fn list(
    config: &HubConfig,
    entries: Vec<AccountEntry>,
    loaded: &(dyn Fn(&AgentId) -> bool + Sync),
) -> Vec<AccountInfo> {
    let Some(base) = base_spec(config) else {
        return Vec::new();
    };
    let default = AccountEntry {
        id: BASE_OPENCODE.into(),
        label: "Default".into(),
    };
    let mut out = Vec::with_capacity(entries.len() + 1);
    for entry in std::iter::once(default).chain(entries) {
        let id = AgentId::new(entry.id.clone());
        let (env, dir) = if entry.id == BASE_OPENCODE {
            (Vec::new(), String::new())
        } else {
            let dir = profile_dir(&config.home, &entry.id);
            (
                profile_env(&config.home, &entry.id),
                dir.to_string_lossy().into_owned(),
            )
        };
        out.push(AccountInfo {
            loaded: loaded(&id),
            auth: auth(&base.program, &env).await,
            profile_dir: dir,
            base: AgentId::new(BASE_OPENCODE),
            label: entry.label,
            id,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    #![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

    #[test]
    fn profile_env_points_every_xdg_folder_into_the_profile() {
        let home = std::path::Path::new("h");
        let env = super::profile_env(home, "opencode-work");
        assert_eq!(env.len(), 3);
        for (key, value) in &env {
            assert!(key.starts_with("XDG_"));
            assert!(std::path::Path::new(value)
                .starts_with(home.join("accounts").join("opencode-work")));
        }
    }
}
