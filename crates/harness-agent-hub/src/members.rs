//! Named agents: personal agents and the chats of Orchestra team members (`harness_core_api::MemberBook`).
//!
//! Everything lives in store settings written only here: the personal agents, each member's own chat, the latest
//! task delegated to each team member, and the chats whose agent has to hear that it was changed.

mod book;

use std::collections::{BTreeMap, BTreeSet};

use harness_core_api::{
    team_member, AgentId, MemberRef, Orchestra, OrchestraNode, OrchestraRole, PersonalAgent,
    SessionId,
};
use rusqlite::Connection;
use serde::{de::DeserializeOwned, Serialize};

use crate::error::HubError;
use crate::hub::HubCtx;
use crate::store;

const PERSONAL: &str = "personalAgents";
/// Member id → its own chat.
const CHATS: &str = "memberChats";
/// Member id → the latest subagent session it got a task in.
const TASKS: &str = "memberTasks";
/// Chats whose agent has not heard its changed name, role or instructions yet.
const CHANGED: &str = "memberChanged";

type Links = BTreeMap<String, SessionId>;

fn read<T: DeserializeOwned + Default>(c: &Connection, key: &str) -> Result<T, HubError> {
    Ok(store::get_setting(c, key)?
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

fn write<T: Serialize>(c: &Connection, key: &str, value: &T) -> Result<(), HubError> {
    store::set_setting(c, key, &serde_json::to_string(value)?)
}

/// The session when it exists and is not archived.
fn live(c: &Connection, id: &SessionId) -> Result<Option<store::SessionRow>, HubError> {
    if store::filter_archived(c, std::slice::from_ref(id), false)?.is_empty() {
        return Ok(None);
    }
    store::load_session(c, id)
}

/// Who the agent of a chat is.
#[derive(Debug, Clone, Default)]
struct Identity {
    name: String,
    agent: AgentId,
    model: String,
    role: Option<OrchestraRole>,
    instructions: String,
    workspace: String,
}

impl From<&PersonalAgent> for Identity {
    fn from(a: &PersonalAgent) -> Self {
        Self {
            name: a.name.clone(),
            agent: a.agent.clone(),
            model: a.model.clone(),
            role: None,
            instructions: a.instructions.clone(),
            workspace: a.workspace_path.clone(),
        }
    }
}

impl From<&OrchestraNode> for Identity {
    fn from(n: &OrchestraNode) -> Self {
        Self {
            name: n.name.clone(),
            agent: n.agent.clone(),
            model: n.model.clone(),
            role: Some(n.role),
            instructions: n.instructions.clone(),
            workspace: String::new(),
        }
    }
}

impl Identity {
    fn load(c: &Connection, member: &str) -> Result<Option<Self>, HubError> {
        Ok(match MemberRef::parse(member) {
            Some(MemberRef::Personal(id)) => read::<Vec<PersonalAgent>>(c, PERSONAL)?
                .iter()
                .find(|a| a.id == id)
                .map(Self::from),
            Some(MemberRef::Team(id)) => read::<Orchestra>(c, crate::orchestra::KEY)?
                .nodes
                .iter()
                .find(|n| n.id == id)
                .map(Self::from),
            None => None,
        })
    }

    /// What the agent is told about itself; `None` when the user gave it nothing.
    fn text(&self) -> Option<String> {
        let mut lines = Vec::new();
        if !self.name.is_empty() {
            lines.push(format!(
                "The user made you as an agent of their own and named you {}. Answer to that name.",
                self.name
            ));
        }
        if let Some(role) = self.role {
            lines.push(format!("Your role in the user's team: {}.", role.label()));
        }
        if !self.instructions.trim().is_empty() {
            lines.push(format!(
                "Your standing instructions from the user, for every task in this chat:\n{}",
                self.instructions.trim()
            ));
        }
        (!lines.is_empty()).then(|| format!("<identity>\n{}\n</identity>", lines.join("\n")))
    }
}

fn identity_of(c: &Connection, session: &SessionId) -> Result<Option<Identity>, HubError> {
    let chats: Links = read(c, CHATS)?;
    match chats.iter().find(|(_, id)| *id == session) {
        Some((member, _)) => Identity::load(c, member),
        None => Ok(None),
    }
}

/// The identity block of a member's own chat, for the session brief.
pub(crate) async fn identity(ctx: &HubCtx, session: &SessionId) -> Option<String> {
    let session = session.clone();
    ctx.store
        .run(move |c| identity_of(c, &session))
        .await
        .ok()
        .flatten()
        .and_then(|i| i.text())
}

fn told(c: &Connection, session: &SessionId) -> Result<bool, HubError> {
    let mut changed: BTreeSet<SessionId> = read(c, CHANGED)?;
    let was = changed.remove(session);
    if was {
        write(c, CHANGED, &changed)?;
    }
    Ok(was)
}

/// The block for the next prompt of a chat whose agent was changed since it was last told who it is.
pub(crate) async fn changed(ctx: &HubCtx, session: &SessionId) -> Option<String> {
    let session = session.clone();
    let identity = ctx
        .store
        .run(move |c| {
            if told(c, &session)? {
                return identity_of(c, &session);
            }
            Ok(None)
        })
        .await
        .ok()
        .flatten()?;
    let text = identity.text().unwrap_or_else(|| {
        "<identity>\nNo name and no standing instructions any more.\n</identity>".into()
    });
    Some(format!(
        "The user changed who you are in this chat. This replaces what you were told before:\n{text}"
    ))
}

fn mark_changed(c: &Connection, member: &str) -> Result<(), HubError> {
    let chats: Links = read(c, CHATS)?;
    if let Some(session) = chats.get(member) {
        let mut changed: BTreeSet<SessionId> = read(c, CHANGED)?;
        if changed.insert(session.clone()) {
            write(c, CHANGED, &changed)?;
        }
    }
    Ok(())
}

/// Team members whose name, role or instructions differ in the graph about to be stored.
pub(crate) fn team_changed(c: &Connection, new: &Orchestra) -> Result<(), HubError> {
    let old: Orchestra = read(c, crate::orchestra::KEY)?;
    for node in &new.nodes {
        let same = old
            .nodes
            .iter()
            .find(|n| n.id == node.id)
            .map_or(true, |n| {
                n.name == node.name && n.role == node.role && n.instructions == node.instructions
            });
        if !same {
            mark_changed(c, &team_member(&node.id))?;
        }
    }
    Ok(())
}

/// Remembers `session` as the latest task of the team member `node`.
pub(crate) async fn record_task(ctx: &HubCtx, node: &str, session: &SessionId) {
    let (member, session) = (team_member(node), session.clone());
    let saved = ctx
        .store
        .run(move |c| {
            let mut tasks: Links = read(c, TASKS)?;
            tasks.insert(member, session);
            write(c, TASKS, &tasks)
        })
        .await;
    if let Err(error) = saved {
        tracing::warn!(%error, "the task of a team member was not recorded");
    }
}

/// The team member called `name`: by node id, then by the name the user gave it, then by its agent.
pub(crate) fn find<'a>(team: &'a [OrchestraNode], name: &str) -> Option<&'a OrchestraNode> {
    team.iter()
        .find(|n| n.id == name)
        .or_else(|| {
            team.iter()
                .find(|n| !n.name.is_empty() && n.name.to_lowercase() == name.to_lowercase())
        })
        .or_else(|| team.iter().find(|n| n.agent.as_str() == name))
}

#[cfg(test)]
mod tests;
