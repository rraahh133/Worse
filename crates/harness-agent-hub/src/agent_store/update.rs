//! Newer versions of the agents installed from the registry (used by [`crate::managed`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use harness_core_api::StoreSource;

use super::installed::{self, Record};
use super::{dir, install, plan_of, registry};
use crate::hub::HubCtx;
use crate::tools::fetch::Progress;

/// The agents of `installed.json`; a broken file is logged and reads as none.
pub(crate) async fn installed_agents(home: &Path) -> Vec<Installed> {
    match installed::load(&dir(home)).await {
        Ok(file) => file.agents.into_iter().map(Installed::from).collect(),
        Err(error) => {
            tracing::warn!(%error, "agent store list not read");
            Vec::new()
        }
    }
}

/// An installed agent as the update list needs it.
pub(crate) struct Installed {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) source: StoreSource,
    pub(crate) program: String,
}

impl From<Record> for Installed {
    fn from(record: Record) -> Self {
        Self {
            id: record.id,
            name: record.name,
            version: record.version,
            source: record.source,
            program: record.program,
        }
    }
}

/// Newest registry version of every installed agent, and why the registry could not be read.
pub(crate) async fn newest(home: &Path) -> (Vec<(String, String)>, Option<String>) {
    let store_dir = dir(home);
    let (index, _, error) = registry::load(&store_dir, true).await;
    let installed = installed_agents(home).await;
    let versions = index
        .agents
        .iter()
        .filter(|agent| {
            installed
                .iter()
                .any(|i| i.id == agent.id && i.source == StoreSource::Registry)
        })
        .map(|agent| (agent.id.clone(), agent.version.clone()))
        .collect();
    (versions, error)
}

/// Installs the registry's version of `id` next to the running one, waits (`idle`, given the earlier program)
/// until that is free and switches over. Any failure leaves the installed version as it was.
pub(crate) async fn update<Idle>(
    ctx: &Arc<HubCtx>,
    id: &str,
    progress: Progress<'_>,
    idle: impl FnOnce(PathBuf) -> Idle,
) -> Result<(), String>
where
    Idle: std::future::Future<Output = ()>,
{
    let store_dir = dir(&ctx.config.home);
    let _slot = crate::setup::InstallSlot::take(&format!("agent-store:{id}"))
        .ok_or("it is already being installed")?;
    let (index, _, _) = registry::load(&store_dir, false).await;
    let agent = index
        .agents
        .iter()
        .find(|a| a.id == id)
        .ok_or("the ACP Registry does not list it any more")?;
    let find = |file: &installed::InstalledFile| {
        file.get(id)
            .cloned()
            .ok_or_else(|| "it is not installed".to_owned())
    };
    let earlier = find(&installed::load(&store_dir).await?)?;
    if earlier.version == agent.version {
        return Ok(());
    }
    let plan = plan_of(agent)?;
    let record = install::install(&store_dir, agent, plan, progress).await?;
    progress("Checking that it starts".to_owned());
    let env: Vec<(String, String)> = earlier
        .env
        .iter()
        .chain(&record.env)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let program = PathBuf::from(&record.program);
    if let Err(error) = crate::managed::answers(&program, &record.args, &env).await {
        if record.dir != earlier.dir {
            let _ = install::remove_files(&store_dir, record.dir.as_deref()).await;
        }
        return Err(error);
    }
    idle(PathBuf::from(&earlier.program)).await;
    // 等待期间用户可能改了环境变量或卸载了它：重新读取后再写入。
    let mut file = installed::load(&store_dir).await?;
    let earlier = find(&file)?;
    let new_dir = record.dir.clone();
    file.put(record);
    installed::save(&store_dir, &file).await?;
    ctx.reload_agents().await;
    if earlier.dir != new_dir {
        if let Err(error) = install::remove_files(&store_dir, earlier.dir.as_deref()).await {
            tracing::warn!(%error, "earlier version of a store agent not removed");
        }
    }
    Ok(())
}
