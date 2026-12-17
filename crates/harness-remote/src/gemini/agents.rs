//! Agent tools of the Gemini Web app: hand work to the user's Harness agents through [`HarnessCore`],
//! only in the chosen project.

use std::fmt::Write as _;
use std::path::Path;

use harness_core_api::{
    AgentId, Availability, CreateSession, HarnessCore, SendMessage, SessionId, TurnStatus,
};
use serde_json::Value;

use super::files::str_arg;

const ANSWER_MAX: usize = 20_000;

pub(crate) fn key(path: &str) -> String {
    path.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

pub(crate) async fn list(core: &dyn HarnessCore) -> Result<String, String> {
    let agents = core.list_agents().await.map_err(|e| e.to_string())?;
    let mut out = String::new();
    for a in agents {
        let state = match a.availability {
            Availability::Available { .. } => "available",
            _ => "not installed",
        };
        let _ = writeln!(out, "{} — {} ({state})", a.id, a.display_name);
    }
    Ok(if out.is_empty() {
        "No agents.".into()
    } else {
        out
    })
}

pub(crate) async fn start(
    core: &dyn HarnessCore,
    root: &Path,
    args: &Value,
) -> Result<String, String> {
    let prompt = str_arg(args, "prompt")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .ok_or("prompt is required")?;
    let agent = str_arg(args, "agent")
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(AgentId::from);
    let session_id = if let Some(id) = str_arg(args, "session_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        own_session(core, root, id).await?;
        SessionId::from(id)
    } else {
        let title: String = prompt.chars().take(60).collect();
        core.create_session(CreateSession {
            workspace_path: root.to_string_lossy().into_owned(),
            workspace_identity: None,
            title: Some(format!("Web AI: {title}")),
            agent: agent.clone(),
            worktree: None,
        })
        .await
        .map_err(|e| e.to_string())?
        .id
    };
    let accepted = core
        .send_message(SendMessage {
            session_id: session_id.clone(),
            text: prompt.to_owned(),
            agent,
            client_message_id: None,
            context: Vec::new(),
        })
        .await
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "Started in session {session_id} (position {} in its queue). Call agent_result with this session_id \
         in a while; the user can watch it in Harness.",
        accepted.position
    ))
}

/// Refuses sessions of other projects.
pub(crate) async fn own_session(
    core: &dyn HarnessCore,
    root: &Path,
    id: &str,
) -> Result<harness_core_api::SessionDetail, String> {
    let detail = core
        .open_session(SessionId::from(id))
        .await
        .map_err(|e| e.to_string())?;
    if key(&detail.summary.workspace_path) != key(&root.to_string_lossy()) {
        return Err("that session belongs to another project".into());
    }
    Ok(detail)
}

pub(crate) async fn result(
    core: &dyn HarnessCore,
    root: &Path,
    args: &Value,
) -> Result<String, String> {
    let id = str_arg(args, "session_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("session_id is required")?;
    let detail = own_session(core, root, id).await?;
    let Some(turn) = detail.turns.last() else {
        return Ok("The session has no turns yet.".into());
    };
    let status = match turn.status {
        TurnStatus::Queued => "queued",
        TurnStatus::Running => "running",
        TurnStatus::Paused => "paused (every agent is out of quota)",
        TurnStatus::Completed => "completed",
        TurnStatus::Cancelled => "cancelled",
        TurnStatus::Failed => "failed",
        TurnStatus::Interrupted => "interrupted",
    };
    let mut out = format!(
        "Status: {status}{}\nTool calls so far: {}\n",
        turn.agent
            .as_ref()
            .map(|a| format!(" (agent {a})"))
            .unwrap_or_default(),
        turn.tool_calls.len()
    );
    if !detail.pending_permissions.is_empty() {
        out.push_str("The agent waits for the user's permission in Harness.\n");
    }
    if let Some(error) = &turn.error {
        let _ = writeln!(out, "Error: {error}");
    }
    let answer: String = turn
        .assistant_text
        .chars()
        .rev()
        .take(ANSWER_MAX)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if !answer.trim().is_empty() {
        let _ = write!(out, "\nLatest answer:\n{answer}");
    }
    Ok(out)
}
