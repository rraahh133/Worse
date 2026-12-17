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

/// A web AI app's calls show live in one running turn (in progress, then done); a quiet web app ends it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn web_tool_calls_show_live_in_one_turn() {
    use harness_core_api::{
        ExternalSay, ExternalToolCall, ToolCallStatus, ToolCallView, TurnStatus,
    };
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
        let call = |id: &str, title: &str, status| ExternalToolCall {
            session_id: summary.id.clone(),
            source: "ChatGPT".into(),
            tool: Some(ToolCallView {
                tool_call_id: id.into(),
                title: title.into(),
                kind: Some("read".into()),
                status: Some(status),
                raw_input: None,
                content: Vec::new(),
                locations: Vec::new(),
                raw_output: None,
            }),
            say: None,
        };
        let say = |say| ExternalToolCall {
            session_id: summary.id.clone(),
            source: "ChatGPT".into(),
            tool: None,
            say: Some(say),
        };
        hub.record_external_tool(call("w1", "read_file a.rs", ToolCallStatus::InProgress))
            .await
            .expect("start");
        hub.record_external_tool(call("w1", "read_file a.rs", ToolCallStatus::Completed))
            .await
            .expect("end");
        hub.record_external_tool(call("w2", "search fn main", ToolCallStatus::InProgress))
            .await
            .expect("2");
        // 网页里用户的新消息开启新回合，之后的思考和工具都在这个回合里。
        hub.record_external_tool(say(ExternalSay::Prompt("fix the bug".into())))
            .await
            .expect("prompt");
        hub.record_external_tool(say(ExternalSay::Thought("look at main".into())))
            .await
            .expect("thought");
        hub.record_external_tool(call("w3", "read_file main.rs", ToolCallStatus::Completed))
            .await
            .expect("3");
        let live = hub.open_session(summary.id.clone()).await.expect("open");
        assert_eq!(live.turns.len(), 2);
        assert_eq!(live.turns[1].user_text, "fix the bug");
        assert_eq!(live.turns[1].thoughts[0].text, "look at main");
        assert_eq!(live.turns[1].status, TurnStatus::Running);
        assert_eq!(live.turns[0].status, TurnStatus::Completed);
        let quiet = ExternalToolCall {
            session_id: summary.id.clone(),
            source: "ChatGPT".into(),
            tool: None,
            say: None,
        };
        hub.record_external_tool(say(ExternalSay::Answer("Done.".into())))
            .await
            .expect("answer");
        hub.record_external_tool(quiet).await.expect("quiet");
        let detail = hub.open_session(summary.id).await.expect("open");
        assert_eq!(detail.turns[1].status, TurnStatus::Completed);
        assert_eq!(detail.turns[1].assistant_text, "Done.");
        let turn = &detail.turns[0];
        assert_eq!(turn.status, TurnStatus::Completed);
        assert!(turn.user_text.starts_with("ChatGPT"));
        let tools: Vec<_> = turn
            .tool_calls
            .iter()
            .map(|t| (t.title.as_str(), t.status))
            .collect();
        assert_eq!(
            tools,
            [
                ("read_file a.rs", Some(ToolCallStatus::Completed)),
                ("search fn main", Some(ToolCallStatus::Completed))
            ]
        );
    }
    let _ = hub.shutdown().await;
    let _ = tokio::fs::remove_dir_all(&home).await;
}
