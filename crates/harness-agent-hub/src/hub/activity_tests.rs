#![allow(clippy::unwrap_used, clippy::expect_used)]

use harness_core_api::{CreateSession, HarnessCore};

use crate::{Hub, HubConfig};

/// `session_activity` lists only sessions with something going on: an idle hub and an idle (but live) session
/// actor give an empty list.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn idle_sessions_are_not_listed() {
    let home = std::env::temp_dir().join(format!(
        "harness-activity-{}",
        uuid::Uuid::new_v4().simple()
    ));
    tokio::fs::create_dir_all(&home).await.expect("temp home");
    let mut config = HubConfig::from_env().expect("config");
    config.home = home.clone();
    config.load_agents_file = false;
    config.turn_snapshots = false;
    let hub = Hub::start(config).await.expect("hub");
    assert_eq!(hub.session_activity().await.expect("activity"), Vec::new());

    // A live but idle actor stays out of the list (skipped when no agent CLI is installed here).
    let created = hub
        .create_session(CreateSession {
            workspace_path: home.to_string_lossy().into_owned(),
            workspace_identity: None,
            title: Some("activity".into()),
            agent: None,
            worktree: None,
        })
        .await;
    if let Ok(summary) = created {
        hub.open_session(summary.id).await.expect("open");
        assert_eq!(hub.session_activity().await.expect("activity"), Vec::new());
    }
    let _ = hub.shutdown().await;
    let _ = tokio::fs::remove_dir_all(&home).await;
}
