//! ACP agent store (`docs/plans/agent-store.md`): lists the public ACP Registry, installs agents into
//! `<home>/agent-store/` and records them in `installed.json`; [`apply`] turns them into agents at hub start.
//!
//! Owner: this module is the only writer of `<home>/agent-store/`. Nothing is installed without an explicit
//! `Install` call; [`update`] replaces an installed one when [`crate::managed`] finds a newer version.

mod auth;
mod custom;
mod icons;
mod install;
mod installed;
mod registry;
mod specs;
mod update;

use std::path::{Path, PathBuf};

use harness_core_api::{
    AgentId, AgentStore, AgentStoreOp, ApiError, ApiResult, EventKind, InstalledAgent, StoreEntry,
};

pub(crate) use install::npm_into;
pub(crate) use specs::apply;
pub(crate) use update::{installed_agents, newest, update};

use crate::hub::Hub;
use installed::InstalledFile;
use registry::{Agent, Index, Plan};

const DIR: &str = "agent-store";
/// Registry ids of agents Harness already has built in (registry id → Harness agent id).
const BUILT_IN: &[(&str, &str)] = &[
    ("claude-acp", "claude-code"),
    ("codex-acp", "codex"),
    ("antigravity-acp", "agy"),
];

pub(crate) fn dir(home: &Path) -> PathBuf {
    home.join(DIR)
}

/// Runs `op` and answers with the fresh listing.
pub(crate) async fn run(hub: &Hub, op: AgentStoreOp) -> ApiResult<AgentStore> {
    if matches!(
        op,
        AgentStoreOp::Updates
            | AgentStoreOp::CheckUpdates
            | AgentStoreOp::Update { .. }
            | AgentStoreOp::RemoveOldCopies
    ) {
        return Ok(AgentStore {
            updates: Some(crate::managed::run(hub, op).await),
            ..AgentStore::default()
        });
    }
    let store_dir = dir(&hub.ctx.config.home);
    let refresh = matches!(op, AgentStoreOp::List { refresh: true });
    let changes_agents = !matches!(op, AgentStoreOp::List { .. } | AgentStoreOp::SignIn { .. });
    let mut sign_in = None;
    match op {
        AgentStoreOp::List { .. }
        | AgentStoreOp::Updates
        | AgentStoreOp::CheckUpdates
        | AgentStoreOp::Update { .. }
        | AgentStoreOp::RemoveOldCopies => {}
        AgentStoreOp::Install { id } => install_agent(hub, &store_dir, &id).await?,
        AgentStoreOp::Uninstall { id } => uninstall(hub, &store_dir, &id).await?,
        AgentStoreOp::SetFailover { id, on } => set_failover(hub, &store_dir, &id, on).await?,
        AgentStoreOp::AddCustom {
            id,
            name,
            program,
            args,
        } => custom::add(hub, &store_dir, &id, &name, &program, args).await?,
        AgentStoreOp::SetEnv { id, key, value } => {
            custom::set_env(&store_dir, &id, &key, value).await?;
        }
        AgentStoreOp::SignIn { id, method } => {
            let file = load_installed(&store_dir).await?;
            let record = match file.get(&id) {
                Some(record) => record.clone(),
                None => account_record(hub, &file, &id)
                    .ok_or_else(|| ApiError::NotFound(format!("installed agent {id}")))?,
            };
            let record = &record;
            // 修复：登录前后 agent 进程和模型列表都还是旧的（OpenCode 一直只显示免费模型）；
            // 先停掉进程、清掉缓存，下一轮按新登录启动并重新读取模型。
            let agent = harness_core_api::AgentId::new(id.clone());
            hub.ctx.pool.stop_agent(&agent).await;
            hub.ctx.forget_advertised(&agent).await;
            sign_in = Some(auth::sign_in(record, method.as_deref()).await?);
        }
    }
    if changes_agents {
        // 安装/卸载/自定义/改环境变量后立即重建 agent 列表，无需重启 Harness。
        hub.ctx.reload_agents().await;
    }
    let mut store = listing(hub, &store_dir, refresh).await?;
    store.sign_in = sign_in;
    Ok(store)
}

/// The `opencode` install as seen by `OpenCode` account `id` (its name and profile env), so its sign-in consoles
/// write that account's logins.
fn account_record(hub: &Hub, file: &InstalledFile, id: &str) -> Option<installed::Record> {
    let spec = hub.ctx.specs.get(&AgentId::new(id.to_owned()))?;
    let mut record = file.get(crate::opencode_accounts::BASE_OPENCODE)?.clone();
    if !id.starts_with("opencode-") {
        return None;
    }
    id.clone_into(&mut record.id);
    record.name = spec.display_name;
    record.env.extend(spec.env);
    Some(record)
}

async fn load_installed(store_dir: &Path) -> ApiResult<InstalledFile> {
    installed::load(store_dir).await.map_err(ApiError::Storage)
}

/// The Harness agent an entry already is, if any (built in, `agents.json`, provider; not the store's own).
fn configured_as(hub: &Hub, installed: &InstalledFile, id: &str) -> Option<AgentId> {
    if let Some((_, agent)) = BUILT_IN.iter().find(|(reg, _)| *reg == id) {
        return Some(AgentId::new((*agent).to_owned()));
    }
    let own = installed.get(id).is_some();
    (!own
        && hub
            .ctx
            .live()
            .config
            .agents
            .iter()
            .any(|a| a.id.as_str() == id))
    .then(|| AgentId::new(id.to_owned()))
}

fn plan_of(agent: &Agent) -> Result<Plan, String> {
    let have_uvx = crate::agents::resolve_program("uvx").is_some();
    registry::plan(agent, &registry::platform(), have_uvx)
}

async fn install_agent(hub: &Hub, store_dir: &Path, id: &str) -> ApiResult<()> {
    let (index, _, error) = registry::load(store_dir, false).await;
    let agent = index
        .agents
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| ApiError::NotFound(error.unwrap_or_else(|| format!("agent {id}"))))?;
    let mut file = load_installed(store_dir).await?;
    if let Some(existing) = configured_as(hub, &file, id) {
        return Err(ApiError::Conflict(format!(
            "{} is already an agent ({existing})",
            agent.name
        )));
    }
    let plan = plan_of(agent).map_err(ApiError::AgentUnavailable)?;
    let _slot = crate::setup::InstallSlot::take(&format!("agent-store:{id}"))
        .ok_or_else(|| ApiError::Busy(format!("{} is already being installed", agent.name)))?;
    let events = hub.ctx.events.clone();
    let owner = id.to_owned();
    let progress = move |line: String| {
        events.emit(
            None,
            EventKind::AgentStoreProgress {
                id: owner.clone(),
                line,
            },
        );
    };
    let record = install::install(store_dir, agent, plan, &progress)
        .await
        .map_err(ApiError::Internal)?;
    file.put(record);
    installed::save(store_dir, &file)
        .await
        .map_err(ApiError::Storage)?;
    progress(format!("Installed {} {}", agent.name, agent.version));
    Ok(())
}

async fn uninstall(hub: &Hub, store_dir: &Path, id: &str) -> ApiResult<()> {
    let mut file = load_installed(store_dir).await?;
    let record = file
        .get(id)
        .cloned()
        .ok_or_else(|| ApiError::NotFound(format!("installed agent {id}")))?;
    install::remove_files(store_dir, record.dir.as_deref())
        .await
        .map_err(ApiError::Busy)?;
    file.agents.retain(|r| r.id != id);
    installed::save(store_dir, &file)
        .await
        .map_err(ApiError::Storage)?;
    update_order(hub, id, false).await
}

async fn set_failover(hub: &Hub, store_dir: &Path, id: &str, on: bool) -> ApiResult<()> {
    let mut file = load_installed(store_dir).await?;
    let record = file
        .agents
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or_else(|| ApiError::NotFound(format!("installed agent {id}")))?;
    record.failover = on;
    installed::save(store_dir, &file)
        .await
        .map_err(ApiError::Storage)?;
    update_order(hub, id, on).await
}

/// Adds the (loaded) agent to the saved failover order or takes it out.
async fn update_order(hub: &Hub, id: &str, on: bool) -> ApiResult<()> {
    let agent = AgentId::new(id.to_owned());
    let mut order = hub.ctx.fallback_order();
    let present = order.contains(&agent);
    if on && !present && hub.ctx.specs.contains_key(&agent) {
        order.push(agent);
    } else if !on && present {
        order.retain(|a| *a != agent);
    } else {
        return Ok(());
    }
    if order.is_empty() {
        return Ok(());
    }
    hub.do_set_fallback(order).await
}

async fn listing(hub: &Hub, store_dir: &Path, refresh: bool) -> ApiResult<AgentStore> {
    let (index, fetched_at, mut error) = registry::load(store_dir, refresh).await;
    let file = match installed::load(store_dir).await {
        Ok(file) => file,
        Err(e) => {
            error = Some(e);
            InstalledFile::default()
        }
    };
    icons::fetch_missing(store_dir, &index.agents).await;
    let entries = index
        .agents
        .iter()
        .map(|agent| entry(hub, store_dir, &file, agent))
        .collect();
    let installed = file
        .agents
        .iter()
        .map(|r| installed_view(hub, &index, r))
        .collect();
    Ok(AgentStore {
        platform: registry::platform(),
        fetched_at,
        error,
        entries,
        installed,
        sign_in: None,
        updates: None,
    })
}

fn entry(hub: &Hub, store_dir: &Path, file: &InstalledFile, agent: &Agent) -> StoreEntry {
    let plan = plan_of(agent);
    let configured = configured_as(hub, file, &agent.id);
    StoreEntry {
        id: agent.id.clone(),
        name: agent.name.clone(),
        version: agent.version.clone(),
        description: agent.description.clone(),
        repository: agent.repository.clone(),
        website: agent.website.clone(),
        authors: agent.authors.clone(),
        license: agent.license.clone(),
        icon_url: agent.icon.clone(),
        icon_path: icons::cached(store_dir, &agent.id),
        kind: plan.as_ref().ok().map(Plan::kind),
        available: plan.is_ok() && configured.is_none(),
        checksum: matches!(&plan, Ok(Plan::Binary(b)) if b.sha256.as_deref().is_some_and(|s| !s.trim().is_empty())),
        source_host: plan.as_ref().ok().and_then(Plan::host),
        unavailable_reason: plan.err(),
        configured_as: configured,
    }
}

fn installed_view(hub: &Hub, index: &Index, record: &installed::Record) -> InstalledAgent {
    let id = AgentId::new(record.id.clone());
    let loaded = hub
        .ctx
        .specs
        .get(&id)
        .is_some_and(|s| s.program == record.program);
    let update = index
        .agents
        .iter()
        .find(|a| a.id == record.id)
        .map(|a| a.version.clone())
        .filter(|v| !v.is_empty() && *v != record.version);
    InstalledAgent {
        id,
        name: record.name.clone(),
        version: record.version.clone(),
        kind: record.kind,
        source: record.source,
        loaded,
        failover: record.failover,
        update,
        command: std::iter::once(&record.program)
            .chain(&record.args)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        env_keys: record.env.keys().cloned().collect(),
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
