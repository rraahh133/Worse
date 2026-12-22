//! Agent tools of the Gemini Web app: hand work to the user's Harness agents through [`HarnessCore`],
//! only in the chosen project.

use std::fmt::Write as _;
use std::path::Path;

use harness_core_api::{
    AgentId, Availability, CreateSession, HarnessCore, SendMessage, SessionId, TurnStatus,
};
use serde_json::{json, Value};

use super::approve::{self, Action};
use super::bound::Place;
use super::files::str_arg;
use super::{guard, Gemini};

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

/// Why the user decides on this start. A new session asks for its own permissions like any chat; a chat in
/// Machine mode does not, so handing it a task is running commands.
fn needs_approval(gemini: &Gemini, place: &Place, session: Option<&str>) -> Option<&'static str> {
    if gemini.mode() == approve::ASK {
        return Some("starts an agent");
    }
    let other = session.filter(|s| Some(*s) != place.session());
    other
        .is_some_and(|s| gemini.machine_chat(s))
        .then_some("gives work to a chat in Machine mode, where everything runs without asking")
}

pub(crate) async fn start(
    gemini: &Gemini,
    core: &dyn HarnessCore,
    place: &Place,
    args: &Value,
) -> Result<String, String> {
    let root = place.root.as_path();
    let prompt = str_arg(args, "prompt")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .ok_or("prompt is required")?;
    let agent = str_arg(args, "agent")
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(AgentId::from);
    let continued = str_arg(args, "session_id")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(id) = continued {
        own_session(core, root, id).await?;
    }
    let action = |reason: &str| Action {
        tool: "start_agent",
        exact: json!([prompt, continued, agent.as_ref().map(ToString::to_string)]),
        shown: format!(
            "start_agent {}",
            prompt.chars().take(400).collect::<String>()
        ),
        reason: reason.to_owned(),
    };
    // 直接读密钥的命令会被拦下；让 agent 代读再用 agent_result 取回也必须由用户决定，Machine 模式也一样。
    if guard::names_login(prompt) {
        approve::confirm(
            gemini,
            place,
            &action("task names files with logins or keys"),
        )?;
    } else if let Some(reason) = needs_approval(gemini, place, continued) {
        approve::gate(gemini, place, &action(reason))?;
    }
    let session_id = if let Some(id) = continued {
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
