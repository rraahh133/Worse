//! The live agent list. `Hub::start` builds it from the built-ins / `agents.json` plus Claude and Codex
//! accounts, agy accounts, API providers and Agent Store installs; [`reload`] builds it again from the same
//! sources while Harness runs, so adding or removing one of those needs no restart.
//!
//! Owner of the agent-derived config fields (`agents`, `agent_kinds`, `agent_defaults`, `key_pools`,
//! `rotate_keys`, `default_fallback_order`): read them through [`HubCtx::live`], not `ctx.config`, which keeps
//! the startup values.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use harness_core_api::{AgentId, EventKind};

use super::HubCtx;
use crate::agents::AgentSpec;
use crate::config::HubConfig;

/// One version of the agent list.
pub(crate) struct Live {
    /// The hub config with every agent source applied.
    pub(crate) config: HubConfig,
    map: HashMap<AgentId, AgentSpec>,
}

impl Live {
    fn new(config: HubConfig) -> Self {
        let map = config
            .agents
            .iter()
            .map(|s| (s.id.clone(), s.clone()))
            .collect();
        Self { config, map }
    }
}

/// Agent specs by id, replaceable while sessions read them.
pub(crate) struct Roster {
    /// The config before accounts, providers and store installs were applied (the reload starts from it).
    base: HubConfig,
    live: RwLock<Arc<Live>>,
    /// One reload at a time.
    reloading: tokio::sync::Mutex<()>,
}

impl Roster {
    pub(crate) fn new(base: HubConfig, applied: HubConfig) -> Self {
        Self {
            base,
            live: RwLock::new(Arc::new(Live::new(applied))),
            reloading: tokio::sync::Mutex::new(()),
        }
    }

    pub(crate) fn snapshot(&self) -> Arc<Live> {
        match self.live.read() {
            Ok(live) => Arc::clone(&live),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    pub(crate) fn get(&self, agent: &AgentId) -> Option<AgentSpec> {
        self.snapshot().map.get(agent).cloned()
    }

    pub(crate) fn contains_key(&self, agent: &AgentId) -> bool {
        self.snapshot().map.contains_key(agent)
    }

    fn set(&self, live: Live) {
        let live = Arc::new(live);
        match self.live.write() {
            Ok(mut slot) => *slot = live,
            Err(poisoned) => *poisoned.into_inner() = live,
        }
    }
}

/// Applies every agent source to `config` (the order `Hub::start` uses).
pub(super) async fn apply_sources(config: &mut HubConfig) {
    // §9.6：额外的 Claude 账号作为独立 agent（各自 CLAUDE_CONFIG_DIR），放在 Claude Code 之后参与 failover。
    crate::accounts::apply(config).await;
    crate::agy_agents::apply(config).await;
    // 自定义 API provider（§9.7）同样变成 agent，排在默认顺序末尾。
    crate::providers::apply(config).await;
    crate::agent_store::apply(config).await;
    // 新功能：OpenCode 多账号（每个账号一套 XDG 目录），基于商店安装的 opencode，所以放在商店之后。
    let opencode = crate::accounts::load(&config.home)
        .await
        .map(|f| f.opencode)
        .unwrap_or_default();
    crate::opencode_accounts::apply(config, opencode).await;
}

/// The saved failover order without agents that no longer exist, plus the `fresh` agents of the default order
/// it lacks, each placed after its nearest earlier neighbour of the default order.
pub(super) fn merge_order(
    saved: Vec<AgentId>,
    known: &dyn Fn(&AgentId) -> bool,
    fresh: &dyn Fn(&AgentId) -> bool,
    defaults: &[AgentId],
) -> Vec<AgentId> {
    let mut order: Vec<AgentId> = saved.into_iter().filter(|a| known(a)).collect();
    for (i, agent) in defaults.iter().enumerate() {
        if order.contains(agent) || !fresh(agent) {
            continue;
        }
        let position = defaults[..i]
            .iter()
            .rev()
            .find_map(|prev| order.iter().position(|a| a == prev))
            .map_or(0, |p| p + 1);
        order.insert(position, agent.clone());
    }
    order
}

fn same_launch(a: &AgentSpec, b: &AgentSpec) -> bool {
    a.program == b.program && a.args == b.args && a.env == b.env
}

impl HubCtx {
    /// The current agent list and the config fields derived from it.
    pub(crate) fn live(&self) -> Arc<Live> {
        self.specs.snapshot()
    }

    /// Forgets what `agent` advertised (modes, models, options), so the next request asks it again: after a
    /// sign-in the model list changes (`OpenCode` offers only its free models until one).
    pub(crate) async fn forget_advertised(&self, agent: &AgentId) {
        if let Ok(mut map) = self.advertised.lock() {
            map.remove(agent);
        }
        let key = format!("{}{agent}", crate::options::CACHE_PREFIX);
        if let Err(error) = self
            .store
            .run(move |c| crate::store::set_setting(c, &key, "{}"))
            .await
        {
            tracing::warn!(%error, "clearing agent options failed");
        }
    }

    /// `result`, after reloading the agent list when it is a success (an account or provider was written).
    pub(crate) async fn then_reload<T>(
        &self,
        result: harness_core_api::ApiResult<T>,
    ) -> harness_core_api::ApiResult<T> {
        let value = result?;
        self.reload_agents().await;
        Ok(value)
    }

    /// Builds the agent list again from its sources (accounts, providers, store installs): new agents become
    /// usable at once, removed ones and ones whose launch changed (a new key, path or profile) are stopped,
    /// and the UI is told with [`EventKind::AgentsChanged`].
    pub(crate) async fn reload_agents(&self) {
        let _one = self.specs.reloading.lock().await;
        let mut config = self.specs.base.clone();
        apply_sources(&mut config).await;
        let old = self.specs.snapshot();
        let next = Live::new(config);
        let stale: Vec<AgentId> = old
            .map
            .iter()
            .filter(|(id, spec)| !next.map.get(*id).is_some_and(|n| same_launch(spec, n)))
            .map(|(id, _)| id.clone())
            .collect();
        self.pool.set_specs(&next.config.agents);
        let order = merge_order(
            self.fallback_order(),
            &|a| next.map.contains_key(a),
            // 只插入本次新加的 agent；用户在本次运行中从顺序里移走的 agent 不能被 reload 又塞回去。
            &|a| !old.map.contains_key(a),
            &next.config.default_fallback_order,
        );
        if let Ok(mut current) = self.fallback.lock() {
            if !order.is_empty() {
                *current = order;
            }
        }
        let added = next
            .map
            .keys()
            .filter(|id| !old.map.contains_key(*id))
            .count();
        tracing::info!(
            agents = next.map.len(),
            added,
            stale = stale.len(),
            "agent list reloaded"
        );
        self.specs.set(next);
        // 修复：删掉或改了 key 的 provider/账号，旧进程还拿着旧配置；停掉后下一轮按新配置启动。
        for agent in &stale {
            self.pool.stop_agent(agent).await;
        }
        self.events.emit(None, EventKind::AgentsChanged);
    }
}

impl HubCtx {
    /// Re-fetches `/models` from an API provider and updates the cache; other agents are asked again with a
    /// `session/new`. Returns true when the advertisement changed.
    pub(crate) async fn refresh_advertised(&self, agent: &AgentId) -> bool {
        let Some(spec) = self.specs.get(agent) else {
            return false;
        };
        if !spec
            .args
            .iter()
            .any(|arg| arg == crate::helpers::FLAG_API_AGENT)
        {
            // 修复：重新探测拿到了新模型（缓存已更新），这里却总是返回 false，已打开的会话收不到
            // SessionOptionsChanged，模型下拉一直是旧列表（例如 Claude Code 更新后看不到 Opus 5.6）。
            return self.probe_advertised(agent, true).await;
        }
        if !matches!(
            spec.probe(),
            harness_core_api::Availability::Available { .. }
        ) {
            return false;
        }
        let _probing = self.probe_lock.lock().await;
        let Ok(connection) = self.pool.acquire(agent, false).await else {
            return false;
        };
        let result = connection
            .call("_agent/refresh_models", serde_json::json!({}))
            .await;
        self.pool.release(agent, connection.generation()).await;
        match result {
            Ok(result) => {
                self.record_advertised(agent, |a| a.merge_response(&result))
                    .await
            }
            Err(error) => {
                tracing::warn!(error = %error.info().message, %agent, "agent models refresh failed");
                false
            }
        }
    }

    /// Modes, models and options `agent` advertised, without session preferences.
    pub(crate) async fn options_view(
        &self,
        agent: AgentId,
    ) -> harness_core_api::ApiResult<harness_core_api::AgentOptions> {
        use crate::options;
        if !self.specs.contains_key(&agent) {
            return Err(harness_core_api::ApiError::NotFound(format!(
                "agent {agent}"
            )));
        }
        let advertised = self.advertised(&agent).await;
        let defaults = self.live().config.agent_defaults.get(&agent).cloned();
        let none = super::Prefs::default();
        Ok(harness_core_api::AgentOptions {
            modes: options::modes_view(agent.clone(), &advertised, &none, defaults.as_ref()),
            models: options::models_view(agent.clone(), &advertised, &none, defaults.as_ref()),
            config: options::config_view(agent, &advertised, &none, defaults.as_ref()),
        })
    }
}
