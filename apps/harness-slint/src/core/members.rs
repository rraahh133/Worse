//! Calls about the named agents (hub API 0.40.0): personal agents and the members of the Orchestra team.

use std::sync::Arc;

use harness_core_api::{self as api, HarnessCore};

use super::Reply;

/// Everything the sidebar shows about agents: the book of members and the team they come from.
#[derive(Debug, Clone, Default)]
pub struct Roster {
    pub members: api::Members,
    pub team: Vec<api::OrchestraNode>,
}

#[derive(Debug)]
pub enum MembersCall {
    Load(Reply<Roster>),
    /// An empty `id` adds the agent.
    Save(api::PersonalAgent, Reply<api::PersonalAgent>),
    Delete(String, Reply<()>),
    /// The member's own chat, made when there is none yet or when `fresh`; answers its session id.
    Open {
        member: String,
        workspace: String,
        fresh: bool,
        reply: Reply<String>,
    },
}

/// Runs `call` against the hub and answers it.
pub(super) async fn run(core: Arc<dyn HarnessCore>, call: MembersCall) {
    match call {
        MembersCall::Load(reply) => {
            let _ = reply.send(load(core.as_ref()).await);
        }
        MembersCall::Save(agent, reply) => {
            let _ = reply.send(core.save_personal_agent(agent).await);
        }
        MembersCall::Delete(id, reply) => {
            let _ = reply.send(core.delete_personal_agent(id).await);
        }
        MembersCall::Open {
            member,
            workspace,
            fresh,
            reply,
        } => {
            let opened = core.open_member_chat(member, workspace, fresh).await;
            let _ = reply.send(opened.map(|s| s.id.0));
        }
    }
}

async fn load(core: &dyn HarnessCore) -> api::ApiResult<Roster> {
    Ok(Roster {
        members: core.members().await?,
        team: core.get_orchestra().await?.nodes,
    })
}

/// The agents of the fake core: enough of each kind to see the list.
pub(crate) fn demo() -> Roster {
    let personal =
        |id: &str, name: &str, avatar: &str, agent: &str, text: &str| api::PersonalAgent {
            id: id.into(),
            name: name.into(),
            avatar: avatar.into(),
            agent: agent.into(),
            instructions: text.into(),
            ..api::PersonalAgent::default()
        };
    let member = |id: &str, name: &str, avatar: &str, role, text: &str| api::OrchestraNode {
        id: id.into(),
        agent: id.split('#').next().unwrap_or(id).into(),
        role,
        name: name.into(),
        avatar: avatar.into(),
        instructions: text.into(),
        ..api::OrchestraNode::default()
    };
    Roster {
        members: api::Members {
            personal: vec![
                personal(
                    "one",
                    "Release notes",
                    "fezz",
                    "claude-code",
                    "Writes the notes of a release from its commits.",
                ),
                personal("two", "Docs", "", "codex", ""),
            ],
            chats: vec![api::MemberChat {
                member: api::personal_member("one"),
                session_id: api::SessionId::new("ui-check-05"),
                task: false,
            }],
        },
        team: vec![
            member("claude-code", "", "", api::OrchestraRole::Orchestrator, ""),
            member(
                "codex",
                "Second pair of eyes",
                "wizo",
                api::OrchestraRole::Reviewer,
                "Reads every diff before it is merged.",
            ),
            member("codex#2", "", "", api::OrchestraRole::Subagent, ""),
        ],
    }
}
