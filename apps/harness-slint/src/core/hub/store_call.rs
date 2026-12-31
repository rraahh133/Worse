//! Agent store calls and what the UI hears back (`Command::AgentStore`).

use std::sync::Arc;

use harness_core_api::{self as api, AgentStoreOp, HarnessCore};
use tokio::sync::mpsc::UnboundedSender;

use super::emit;
use crate::core::{Event, StoreEvent, STORE_CUSTOM};

pub(super) async fn run(core: Arc<dyn HarnessCore>, ev: UnboundedSender<Event>, op: AgentStoreOp) {
    let event = if matches!(
        op,
        AgentStoreOp::Updates
            | AgentStoreOp::CheckUpdates
            | AgentStoreOp::Update { .. }
            | AgentStoreOp::RemoveOldCopies
    ) {
        let result = core.agent_store(op).await.map_err(|e| e.to_string());
        StoreEvent::Updates(result.map(|store| Box::new(store.updates.unwrap_or_default())))
    } else {
        listing(&*core, op).await
    };
    emit(&ev, Event::AgentStore(event));
}

async fn listing(core: &dyn HarnessCore, op: AgentStoreOp) -> StoreEvent {
    let target = match &op {
        AgentStoreOp::AddCustom { .. } => Some(STORE_CUSTOM.to_owned()),
        AgentStoreOp::Install { id }
        | AgentStoreOp::Uninstall { id }
        | AgentStoreOp::SetFailover { id, .. }
        | AgentStoreOp::SetEnv { id, .. }
        | AgentStoreOp::SignIn { id, .. } => Some(id.clone()),
        _ => None,
    };
    let (result, failed): (Result<api::AgentStore, String>, _) = match core.agent_store(op).await {
        Ok(store) => (Ok(store), None),
        // 操作失败时仍刷新列表，并把错误挂到对应卡片上。
        Err(error) => match target {
            Some(id) => (
                core.agent_store(AgentStoreOp::List { refresh: false })
                    .await
                    .map_err(|e| e.to_string()),
                Some((id, error.to_string())),
            ),
            None => (Err(error.to_string()), None),
        },
    };
    StoreEvent::Listing {
        result: result.map(Box::new),
        failed,
    }
}
