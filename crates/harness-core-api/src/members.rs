//! Named agents the user talks to by name (API 0.40.0): personal agents, and the members of the Orchestra team.
//!
//! A member is addressed as `personal:<agent id>` or `team:<node id>`. Each has one chat of its own that goes on
//! until the user starts a new one.

use serde::{Deserialize, Serialize};

use crate::types::{AgentId, SessionId, SessionSummary};
use crate::{unsupported, ApiResult, BoxFuture};

/// Longest name of a personal agent or a team member.
pub const MAX_MEMBER_NAME: usize = 40;
/// Most personal agents.
pub const MAX_PERSONAL_AGENTS: usize = 32;

const PERSONAL: &str = "personal:";
const TEAM: &str = "team:";

/// Member id of the personal agent `id`.
#[must_use]
pub fn personal_member(id: &str) -> String {
    format!("{PERSONAL}{id}")
}

/// Member id of the Orchestra node `id`.
#[must_use]
pub fn team_member(id: &str) -> String {
    format!("{TEAM}{id}")
}

/// Which kind of member an id names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberRef<'a> {
    Personal(&'a str),
    Team(&'a str),
}

impl<'a> MemberRef<'a> {
    #[must_use]
    pub fn parse(member: &'a str) -> Option<Self> {
        if let Some(id) = member.strip_prefix(PERSONAL) {
            return Some(Self::Personal(id));
        }
        member.strip_prefix(TEAM).map(Self::Team)
    }
}

/// An agent the user made: a CLI with a name, a face, standing instructions and one ongoing chat.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersonalAgent {
    /// Empty when saving a new one: the hub gives it an id.
    pub id: String,
    pub name: String,
    /// Picture shown for it; empty = the logo of its agent.
    pub avatar: String,
    pub agent: AgentId,
    /// Model it runs with; empty = the agent's default.
    pub model: String,
    pub instructions: String,
    /// Folder it works in; empty = a folder of its own under the Harness data folder.
    pub workspace_path: String,
}

/// A chat that belongs to a member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberChat {
    pub member: String,
    pub session_id: SessionId,
    /// The latest task delegated to it (a subagent session) instead of its own chat with the user.
    pub task: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Members {
    pub personal: Vec<PersonalAgent>,
    /// Chats that still exist, personal and team.
    pub chats: Vec<MemberChat>,
}

/// The member part of [`crate::HarnessCore`].
pub trait MemberBook: Send + Sync {
    fn members(&self) -> BoxFuture<'_, ApiResult<Members>> {
        unsupported("members")
    }

    /// Adds (`id` empty) or changes a personal agent. Its chat takes over the new name, agent and model; new
    /// instructions reach the agent with the next message.
    fn save_personal_agent(&self, agent: PersonalAgent) -> BoxFuture<'_, ApiResult<PersonalAgent>> {
        let _ = agent;
        unsupported("save_personal_agent")
    }

    /// Removes a personal agent. Its chat stays as an ordinary session.
    fn delete_personal_agent(&self, id: String) -> BoxFuture<'_, ApiResult<()>> {
        let _ = id;
        unsupported("delete_personal_agent")
    }

    /// The member's own chat; made in `workspace_path` when there is none yet, or when `fresh` (the old one stays
    /// as an ordinary session). A personal agent uses its own folder instead of `workspace_path`.
    fn open_member_chat(
        &self,
        member: String,
        workspace_path: String,
        fresh: bool,
    ) -> BoxFuture<'_, ApiResult<SessionSummary>> {
        let _ = (member, workspace_path, fresh);
        unsupported("open_member_chat")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_ids_name_their_kind() {
        assert_eq!(
            MemberRef::parse(&personal_member("agt_1")),
            Some(MemberRef::Personal("agt_1"))
        );
        assert_eq!(
            MemberRef::parse(&team_member("codex#2")),
            Some(MemberRef::Team("codex#2"))
        );
        assert_eq!(MemberRef::parse("codex"), None);
    }
}
