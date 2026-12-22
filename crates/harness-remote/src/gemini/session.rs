//! Harness chats for the web AI apps: `read_session` returns the transcript of the chat open in Harness
//! (or another chat of the same project) so the web model can pick up where it stopped; `list_sessions`
//! lists the project's recent chats.

use std::fmt::Write as _;
use std::path::Path;

use harness_core_api::{HarnessCore, ListSessions, TurnStatus, TurnView};
use serde_json::Value;

use super::agents::{key, own_session};
use super::bound::Place;
use super::files::str_arg;
use super::Gemini;

/// Longest transcript handed back (the agent's `OUTPUT_MAX`).
const TEXT_MAX: usize = 30_000;
const USER_MAX: usize = 4_000;
const ANSWER_MAX: usize = 8_000;
const TOOLS_MAX: usize = 25;
const TURNS_DEFAULT: u64 = 10;
const TURNS_MAX: u64 = 50;

fn cut(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let head: String = text.chars().take(max).collect();
    format!("{head} … [cut]")
}

fn status(turn: &TurnView) -> &'static str {
    match turn.status {
        TurnStatus::Queued => "queued",
        TurnStatus::Running => "running",
        TurnStatus::Paused => "paused",
        TurnStatus::Completed => "completed",
        TurnStatus::Cancelled => "cancelled",
        TurnStatus::Failed => "failed",
        TurnStatus::Interrupted => "interrupted",
    }
}

fn turn_text(turn: &TurnView) -> String {
    let mut out = format!(
        "## Turn {} ({})\nUser: {}\n",
        turn.seq,
        status(turn),
        cut(&turn.user_text, USER_MAX)
    );
    if !turn.tool_calls.is_empty() {
        let titles: Vec<&str> = turn
            .tool_calls
            .iter()
            .take(TOOLS_MAX)
            .map(|t| t.title.as_str())
            .collect();
        let more = turn.tool_calls.len().saturating_sub(TOOLS_MAX);
        let _ = write!(out, "Tools: {}", titles.join("; "));
        if more > 0 {
            let _ = write!(out, "; … {more} more");
        }
        out.push('\n');
    }
    let agent = turn
        .agent
        .as_ref()
        .map_or_else(String::new, |a| format!(" ({a})"));
    let _ = writeln!(
        out,
        "Agent{agent}: {}",
        cut(&turn.assistant_text, ANSWER_MAX)
    );
    if let Some(error) = &turn.error {
        let _ = writeln!(out, "Error: {error}");
    }
    out
}

/// `read_session`: the chat it works in (default) or `session_id`, newest `turns` turns.
pub(crate) async fn read(
    core: &dyn HarnessCore,
    place: &Place,
    args: &Value,
) -> Result<String, String> {
    let id = str_arg(args, "session_id")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| place.chat.as_ref().map(|f| f.session.clone()))
        .ok_or("No chat is open in Harness. Ask the user to open one, or pass session_id from list_sessions.")?;
    let detail = own_session(core, &place.root, &id).await?;
    let wanted = args
        .get("turns")
        .and_then(Value::as_u64)
        .unwrap_or(TURNS_DEFAULT)
        .clamp(1, TURNS_MAX);
    let wanted = usize::try_from(wanted).unwrap_or(usize::MAX);
    // 从最新的轮次往回取，超出预算就停，保证最近的上下文一定在。
    let mut parts = Vec::new();
    let mut used = 0;
    for turn in detail.turns.iter().rev().take(wanted) {
        let text = turn_text(turn);
        if used + text.len() > TEXT_MAX && !parts.is_empty() {
            break;
        }
        used += text.len();
        parts.push(text);
    }
    parts.reverse();
    let summary = &detail.summary;
    let mut out = format!(
        "Harness chat \"{}\" (session {}), folder {}, agent {}, {} turns; showing the last {}.\n",
        summary.title,
        summary.id,
        summary.workspace_path,
        summary.active_agent,
        detail.turns.len(),
        parts.len()
    );
    if !detail.plan.is_empty() {
        out.push_str("Current plan:\n");
        for entry in &detail.plan {
            let _ = writeln!(out, "- {}", entry.content);
        }
    }
    if !detail.pending_permissions.is_empty() {
        out.push_str("The agent waits for the user's permission in Harness.\n");
    }
    out.push('\n');
    out.push_str(&parts.join("\n"));
    Ok(out)
}

/// `list_sessions`: recent chats of the project, newest first, the open one marked.
pub(crate) async fn list(
    gemini: &Gemini,
    core: &dyn HarnessCore,
    root: &Path,
    args: &Value,
) -> Result<String, String> {
    let query = str_arg(args, "query")
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(str::to_owned);
    let sessions = core
        .list_sessions(ListSessions {
            workspace_key: None,
            query,
            limit: Some(200),
        })
        .await
        .map_err(|e| e.to_string())?;
    let open = gemini.focus().map(|f| f.session);
    let root = key(&root.to_string_lossy());
    let mut out = String::new();
    for s in sessions
        .iter()
        .filter(|s| key(&s.workspace_path) == root)
        .take(20)
    {
        let mark = if open.as_deref() == Some(s.id.0.as_str()) {
            " [open in Harness]"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "{} — \"{}\", {} turns, agent {}{mark}",
            s.id, s.title, s.turn_count, s.active_agent
        );
    }
    if out.is_empty() {
        out.push_str("No Harness chats in this project yet.");
    }
    Ok(out)
}
