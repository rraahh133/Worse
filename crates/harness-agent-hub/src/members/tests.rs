#![allow(clippy::unwrap_used, clippy::expect_used)]

use harness_core_api::{
    personal_member, ApiError, HarnessCore, MemberBook, Members, MAX_MEMBER_NAME,
};

use super::*;
use crate::hub::Hub;
use crate::{agents, HubConfig};

/// A hub with two agents that count as installed (this test binary) and are never started.
async fn hub() -> (std::sync::Arc<Hub>, std::path::PathBuf) {
    let home =
        std::env::temp_dir().join(format!("harness-members-{}", uuid::Uuid::new_v4().simple()));
    tokio::fs::create_dir_all(&home).await.expect("temp home");
    let mut config = HubConfig::from_env().expect("config");
    config.home = home.clone();
    config.load_agents_file = false;
    config.turn_snapshots = false;
    let program = std::env::current_exe()
        .expect("exe")
        .to_string_lossy()
        .into_owned();
    config.agents = ["one", "two"]
        .into_iter()
        .map(|id| agents::AgentSpec {
            id: AgentId::new(id),
            display_name: id.to_uppercase(),
            program: program.clone(),
            args: Vec::new(),
            env: Vec::new(),
            install_hint: String::new(),
            transport: agents::Transport::Acp,
            dialect: agents::ErrorDialect::Generic,
        })
        .collect();
    (Hub::start(config).await.expect("hub"), home)
}

async fn close(hub: std::sync::Arc<Hub>, home: std::path::PathBuf) {
    let _ = hub.shutdown().await;
    let _ = tokio::fs::remove_dir_all(&home).await;
}

fn nova() -> PersonalAgent {
    PersonalAgent {
        name: " Nova ".into(),
        avatar: "fezz".into(),
        agent: AgentId::new("one"),
        instructions: "Answer in haiku.".into(),
        ..PersonalAgent::default()
    }
}

fn node(id: &str, name: &str) -> OrchestraNode {
    OrchestraNode {
        id: id.into(),
        agent: AgentId::new("one"),
        role: OrchestraRole::Reviewer,
        name: name.into(),
        ..OrchestraNode::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_personal_agent_keeps_one_chat_and_knows_who_it_is() {
    let (hub, home) = hub().await;
    let saved = hub.save_personal_agent(nova()).await.expect("save");
    assert_eq!(saved.name, "Nova");
    let member = personal_member(&saved.id);
    let chat = hub
        .open_member_chat(member.clone(), "ignored".into(), false)
        .await
        .expect("chat");
    assert_eq!(chat.title, "Nova");
    // Without a folder it works in one of its own.
    assert!(std::path::Path::new(&chat.workspace_path).starts_with(&home));
    let again = hub
        .open_member_chat(member.clone(), String::new(), false)
        .await
        .expect("again");
    assert_eq!(again.id, chat.id);
    let told = identity(&hub.ctx, &chat.id).await.expect("identity");
    assert!(told.contains("Nova") && told.contains("Answer in haiku."));
    assert_eq!(changed(&hub.ctx, &chat.id).await, None);

    // Another name, agent and instructions: the open chat takes them over and the agent hears it once.
    let edited = PersonalAgent {
        name: "Vega".into(),
        agent: AgentId::new("two"),
        instructions: "Answer in prose.".into(),
        ..saved.clone()
    };
    hub.save_personal_agent(edited).await.expect("edit");
    let summary = hub
        .open_session(chat.id.clone())
        .await
        .expect("open")
        .summary;
    assert_eq!(summary.title, "Vega");
    assert_eq!(summary.active_agent.as_str(), "two");
    let told = changed(&hub.ctx, &chat.id).await.expect("changed");
    assert!(told.contains("Vega") && told.contains("Answer in prose."));
    assert_eq!(changed(&hub.ctx, &chat.id).await, None);

    // A new chat leaves the old one as an ordinary session.
    let fresh = hub
        .open_member_chat(member, String::new(), true)
        .await
        .expect("fresh");
    assert_ne!(fresh.id, chat.id);
    assert_eq!(identity(&hub.ctx, &chat.id).await, None);
    hub.delete_personal_agent(saved.id).await.expect("delete");
    assert_eq!(hub.members().await.expect("members"), Members::default());
    assert!(hub.open_session(fresh.id).await.is_ok());
    close(hub, home).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_archived_chat_is_not_reopened() {
    let (hub, home) = hub().await;
    let saved = hub.save_personal_agent(nova()).await.expect("save");
    let member = personal_member(&saved.id);
    let chat = hub
        .open_member_chat(member.clone(), String::new(), false)
        .await
        .expect("chat");
    hub.archive_sessions(vec![chat.id.clone()])
        .await
        .expect("archive");
    assert_eq!(hub.members().await.expect("members").chats, Vec::new());
    let next = hub
        .open_member_chat(member, String::new(), false)
        .await
        .expect("next");
    assert_ne!(next.id, chat.id);
    close(hub, home).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unusable_agents_are_refused() {
    let (hub, home) = hub().await;
    for bad in [
        PersonalAgent {
            name: "  ".into(),
            ..nova()
        },
        PersonalAgent {
            name: "x".repeat(MAX_MEMBER_NAME + 1),
            ..nova()
        },
        PersonalAgent {
            agent: AgentId::new("nobody"),
            ..nova()
        },
        PersonalAgent {
            workspace_path: home.join("missing").to_string_lossy().into_owned(),
            ..nova()
        },
        PersonalAgent {
            id: "../elsewhere".into(),
            ..nova()
        },
    ] {
        assert!(matches!(
            hub.save_personal_agent(bad).await,
            Err(ApiError::InvalidArgument(_))
        ));
    }
    assert!(hub
        .open_member_chat("personal:../x".into(), String::new(), false)
        .await
        .is_err());
    close(hub, home).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_team_member_has_a_chat_in_the_project_and_its_latest_task() {
    let (hub, home) = hub().await;
    let mut graph = Orchestra {
        nodes: vec![node("one", "Rex")],
        edges: Vec::new(),
    };
    hub.set_orchestra(graph.clone()).await.expect("graph");
    let project = home.to_string_lossy().into_owned();
    let chat = hub
        .open_member_chat(team_member("one"), project.clone(), false)
        .await
        .expect("chat");
    assert_eq!(chat.title, "Rex");
    assert_eq!(chat.workspace_path, project);
    let told = identity(&hub.ctx, &chat.id).await.expect("identity");
    assert!(told.contains("QC / Reviewer"));

    record_task(&hub.ctx, "one", &chat.id).await;
    let chats = hub.members().await.expect("members").chats;
    assert_eq!(chats.iter().filter(|c| c.task).count(), 1);
    assert_eq!(chats.len(), 2);

    graph.nodes[0].instructions = "Be strict.".into();
    hub.set_orchestra(graph).await.expect("edit");
    let told = changed(&hub.ctx, &chat.id).await.expect("changed");
    assert!(told.contains("Be strict."));
    close(hub, home).await;
}

#[test]
fn a_task_can_name_the_member() {
    let team = [node("one", ""), node("one#2", "Rex"), node("one#3", "One")];
    let id = |name| find(&team, name).map(|n| n.id.as_str());
    assert_eq!(id("one"), Some("one"));
    assert_eq!(id("one#3"), Some("one#3"));
    assert_eq!(id("rex"), Some("one#2"));
    assert_eq!(id("nobody"), None);
}
