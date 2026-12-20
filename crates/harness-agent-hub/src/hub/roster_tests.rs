#![allow(clippy::unwrap_used, clippy::expect_used)]

use harness_core_api::{AddProvider, AgentId, HarnessCore};

use super::roster::merge_order;
use crate::{Hub, HubConfig};

async fn agent_ids(hub: &Hub) -> Vec<String> {
    let agents = hub.list_agents().await.expect("agents");
    agents.into_iter().map(|a| a.id.0).collect()
}

/// A provider added or removed while the hub runs is usable / gone at once: agent list, failover order and
/// spec lookup follow without a restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn providers_join_and_leave_without_restart() {
    let home =
        std::env::temp_dir().join(format!("harness-roster-{}", uuid::Uuid::new_v4().simple()));
    tokio::fs::create_dir_all(&home).await.expect("temp home");
    let mut config = HubConfig::from_env().expect("config");
    config.home = home.clone();
    config.load_agents_file = false;
    config.turn_snapshots = false;
    let hub = Hub::start(config).await.expect("hub");
    let before = agent_ids(&hub).await;

    let added = hub
        .add_provider(AddProvider {
            label: "Live test".into(),
            base_url: "http://127.0.0.1:9/v1".into(),
            model: "m".into(),
            api_key: "key".into(),
            kind: String::new(),
        })
        .await
        .expect("add");
    let id = added.id.0.clone();
    let after = agent_ids(&hub).await;
    assert!(after.contains(&id), "{after:?}");
    assert_eq!(after.len(), before.len() + 1);
    assert!(hub.ctx.specs.contains_key(&AgentId::new(id.clone())));
    let order = hub.get_fallback_order().await.expect("order");
    assert!(order.iter().any(|a| a.0 == id), "{order:?}");

    hub.remove_provider(AgentId::new(id.clone()))
        .await
        .expect("remove");
    assert_eq!(agent_ids(&hub).await, before);
    let order = hub.get_fallback_order().await.expect("order");
    assert!(!order.iter().any(|a| a.0 == id), "{order:?}");

    let _ = hub.shutdown().await;
    let _ = tokio::fs::remove_dir_all(&home).await;
}

#[test]
fn merge_keeps_removed_agents_out_and_places_new_ones() {
    let ids = |v: &[&str]| {
        v.iter()
            .map(|s| AgentId::new((*s).to_owned()))
            .collect::<Vec<_>>()
    };
    let defaults = ids(&["claude", "acct", "codex", "api"]);
    // The user took codex out of the order; only the fresh `acct` is put back, after claude.
    let saved = ids(&["claude", "gone", "api"]);
    let merged = merge_order(saved, &|a| a.0 != "gone", &|a| a.0 == "acct", &defaults);
    assert_eq!(merged, ids(&["claude", "acct", "api"]));
}
