//! Turns `installed.json` into agents at hub start (after `agents.json`, accounts and providers).

use harness_core_api::AgentId;

use super::installed::{self, Record};
use crate::agents::{AgentSpec, ErrorDialect, Transport};
use crate::config::HubConfig;

/// Adds the store agents. An id that is already an agent is skipped (built-ins and `agents.json` win); only
/// agents with `failover` join the default failover order. A broken file is logged and skipped.
pub(crate) async fn apply(config: &mut HubConfig) {
    let file = match installed::load(&super::dir(&config.home)).await {
        Ok(file) => file,
        Err(error) => {
            tracing::warn!(%error, "agent store list ignored");
            return;
        }
    };
    for record in &file.agents {
        let id = AgentId::new(record.id.clone());
        if config.agents.iter().any(|a| a.id == id) {
            tracing::warn!(agent = %id, "agent store entry shadowed by an existing agent");
            continue;
        }
        if record.failover {
            config.default_fallback_order.push(id.clone());
        }
        config.agents.push(spec_of(id, record));
    }
}

pub(super) fn spec_of(id: AgentId, record: &Record) -> AgentSpec {
    AgentSpec {
        id,
        display_name: record.name.clone(),
        program: record.program.clone(),
        args: record.args.clone(),
        env: record
            .env
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        install_hint: "installed from the Agent store; reinstall it in Settings › Agents › Store"
            .into(),
        transport: Transport::Acp,
        dialect: ErrorDialect::Generic,
    }
}
