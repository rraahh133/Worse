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

/// A web AI app's tool calls become one finished turn of the chat; a second call soon after joins it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn web_tool_calls_join_one_turn() {
    let home = std::env::temp_dir().join(format!("harness-web-{}", uuid::Uuid::new_v4().simple()));
    tokio::fs::create_dir_all(&home).await.expect("temp home");
    let mut config = HubConfig::from_env().expect("config");
    config.home = home.clone();
    config.load_agents_file = false;
    config.turn_snapshots = false;
    let hub = Hub::start(config).await.expect("hub");
    let created = hub
        .create_session(CreateSession {
            workspace_path: home.to_string_lossy().into_owned(),
            workspace_identity: None,
            title: Some("web".into()),
            agent: None,
            worktree: None,
        })
        .await;
    // 本机没有可用的 agent CLI 时无法建会话，跳过。
    if let Ok(summary) = created {
        for title in ["read_file a.rs", "search fn main"] {
            let tool = harness_core_api::ToolCallView {
                tool_call_id: "web-1".into(),
                title: title.into(),
                kind: Some("read".into()),
                status: None,
                raw_input: None,
                content: Vec::new(),
                locations: Vec::new(),
                raw_output: Some("ok".into()),
            };
            let call = harness_core_api::ExternalToolCall {
                session_id: summary.id.clone(),
                source: "ChatGPT".into(),
                tool,
            };
            hub.record_external_tool(call).await.expect("record");
        }
        let detail = hub.open_session(summary.id).await.expect("open");
        assert_eq!(detail.turns.len(), 1);
        let turn = &detail.turns[0];
        assert!(turn.user_text.starts_with("ChatGPT"));
        let titles: Vec<_> = turn.tool_calls.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["read_file a.rs", "search fn main"]);
    }
    let _ = hub.shutdown().await;
    let _ = tokio::fs::remove_dir_all(&home).await;
}
