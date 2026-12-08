//! One agent entry per Antigravity account, so the picker can pin a session to an account.
//!
//! Every agy agent runs on its own isolated profile ([`crate::agy_profile`]): the base `agy` agent on the
//! default account, each other account as `agy-account-<id>`. Nothing is swapped when an agent starts, so
//! accounts can run side by side and the user's own agy login is never touched.

use harness_agent_config::AgentKind;
use harness_core_api::AgentId;

use crate::agy_accounts as accounts;
use crate::agy_profile::{self, DEFAULT};
use crate::config::HubConfig;

pub(crate) const BASE_AGY: &str = "agy";
pub(crate) const PREFIX: &str = "agy-account-";

/// The agent that runs account `id` (the base agent for the default account).
pub(crate) fn agent_of(id: &str) -> AgentId {
    if id == DEFAULT {
        AgentId::new(BASE_AGY)
    } else {
        AgentId::new(format!("{PREFIX}{id}"))
    }
}

// 修复：agy 原来只有一个全局登录，账号之间靠交换凭据切换，和 Harness 外的 agy 登录互相覆盖、切换后发现还是同一个
// 账号。现在每个账号是独立 profile（自己的 HOME + 文件 token），base agy 用 Default 账号。
/// Gives the base agy agent the default profile and adds an agent per other account after it.
pub(crate) async fn apply(config: &mut HubConfig) {
    let file = match accounts::load(&config.home).await {
        Ok(file) => file,
        Err(error) => {
            tracing::warn!(%error, "agy_accounts.json ignored");
            accounts::AgyFile::default()
        }
    };
    let home = config.home.clone();
    let Some(base) = config.agents.iter_mut().find(|a| a.id.as_str() == BASE_AGY) else {
        return;
    };
    agy_profile::prepare(&home, DEFAULT);
    base.env.extend(agy_profile::env(&home, DEFAULT));
    let base = base.clone();
    let mut position = config
        .default_fallback_order
        .iter()
        .position(|a| a.as_str() == BASE_AGY)
        .map_or(config.default_fallback_order.len(), |i| i + 1);
    for entry in file.accounts.iter().filter(|a| a.id != DEFAULT) {
        let id = agent_of(&entry.id);
        if config.agents.iter().any(|a| a.id == id) {
            continue;
        }
        agy_profile::prepare(&home, &entry.id);
        let mut spec = base.clone();
        spec.id = id.clone();
        spec.display_name = format!("{} · {}", base.display_name, entry.name);
        let own = agy_profile::env(&home, &entry.id);
        spec.env
            .retain(|(k, _)| !own.iter().any(|(name, _)| name == k));
        spec.env.extend(own);
        config.agent_kinds.insert(id.clone(), AgentKind::Agy);
        config.default_fallback_order.insert(position, id);
        position += 1;
        config.agents.push(spec);
    }
}
