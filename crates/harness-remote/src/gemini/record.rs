//! Web tool calls show live in the chat open in Harness (`HarnessCore::record_external_tool`, API 0.34.0):
//! a running "`ChatGPT` is working" turn, each call in progress then done, edits as diffs. After [`QUIET`] without
//! a call the turn ends; the chat's next agent gets it in its catch-up like any earlier turn.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use harness_core_api::{
    ExternalSay, ExternalToolCall, HarnessCore, SessionId, ToolCallStatus, ToolCallView,
    ToolContent, ToolLocation,
};
use serde_json::Value;

use super::files::{inside, str_arg};

/// The web app counts as done after this long without a call.
const QUIET: Duration = Duration::from_secs(90);
/// After the model's final answer the turn ends sooner.
const AFTER_ANSWER: Duration = Duration::from_secs(20);
const INPUT_MAX: usize = 4 * 1024;
const OUTPUT_MAX: usize = 64 * 1024;

fn cap(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

fn kind(name: &str) -> &'static str {
    match name {
        "write_file" | "edit_file" => "edit",
        "run_command" | "command_output" => "execute",
        "search" => "search",
        "read_file" | "list_dir" => "read",
        _ => "other",
    }
}

/// A new id for one web call.
pub(crate) fn new_id() -> String {
    let token = super::oauth::random_token();
    format!("web-{}", token.chars().take(12).collect::<String>())
}

/// The ACP-style view of one web call: in progress (`done: None`) or finished (`Some((ok, text))`).
pub(crate) fn view(
    root: &Path,
    id: &str,
    name: &str,
    title: String,
    args: &Value,
    done: Option<(bool, &str)>,
) -> ToolCallView {
    let path = str_arg(args, "path").and_then(|p| inside(root, p).ok());
    let path = path.map(|p| p.to_string_lossy().into_owned());
    let mut content = Vec::new();
    if let (Some((true, _)), Some(path), "edit_file" | "write_file") = (done, &path, name) {
        let new_text = str_arg(args, "new_string").or_else(|| str_arg(args, "content"));
        content.push(ToolContent::Diff {
            path: path.clone(),
            old_text: str_arg(args, "old_string").map(str::to_owned),
            new_text: new_text.unwrap_or_default().to_owned(),
        });
    }
    if let Some((_, text)) = done {
        content.push(ToolContent::Text {
            text: cap(text, OUTPUT_MAX),
        });
    }
    ToolCallView {
        tool_call_id: id.to_owned(),
        title,
        kind: Some(kind(name).into()),
        status: Some(match done {
            None => ToolCallStatus::InProgress,
            Some((true, _)) => ToolCallStatus::Completed,
            Some((false, _)) => ToolCallStatus::Failed,
        }),
        raw_input: Some(cap(&args.to_string(), INPUT_MAX)),
        content,
        locations: path
            .map(|path| ToolLocation { path, line: None })
            .into_iter()
            .collect(),
        raw_output: done.map(|(_, text)| cap(text, OUTPUT_MAX)),
    }
}

/// Calls per chat, so a quiet timer that sees a newer call does nothing.
static CALLS: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

fn bump(session: &SessionId) -> u64 {
    let mut slot = CALLS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let n = slot
        .get_or_insert_with(HashMap::new)
        .entry(session.0.clone())
        .or_insert(0);
    *n += 1;
    *n
}

fn latest(session: &SessionId) -> Option<u64> {
    CALLS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .and_then(|m| m.get(&session.0).copied())
}

async fn send(
    core: &dyn HarnessCore,
    session: SessionId,
    app: &str,
    tool: Option<ToolCallView>,
    say: Option<ExternalSay>,
) {
    let call = ExternalToolCall {
        session_id: session,
        source: app.to_owned(),
        tool,
        say,
    };
    // 尽力而为：聊天正忙或 hub 太慢时跳过，不影响网页端的调用。
    let _ = tokio::time::timeout(Duration::from_secs(3), core.record_external_tool(call)).await;
}

/// Ends the running turn after `quiet` unless another update comes first.
fn close_when_quiet(core: &Arc<dyn HarnessCore>, session: SessionId, app: &str, quiet: Duration) {
    let n = bump(&session);
    let (core, app) = (Arc::clone(core), app.to_owned());
    tokio::spawn(async move {
        tokio::time::sleep(quiet).await;
        if latest(&session) == Some(n) {
            send(core.as_ref(), session, &app, None, None).await;
        }
    });
}

/// A call started in `session` (the chat open in Harness), after the model's `why` as a thought.
pub(crate) async fn started(
    core: &dyn HarnessCore,
    session: SessionId,
    app: &str,
    why: Option<&str>,
    tool: ToolCallView,
) {
    bump(&session);
    let why = why.map(str::trim).filter(|w| !w.is_empty());
    if let Some(why) = why {
        let say = Some(ExternalSay::Thought(why.to_owned()));
        send(core, session.clone(), app, None, say).await;
    }
    send(core, session, app, Some(tool), None).await;
}

/// A call ended; the turn ends after [`QUIET`] unless another call comes first.
pub(crate) async fn finished(
    core: &Arc<dyn HarnessCore>,
    session: SessionId,
    app: &str,
    tool: ToolCallView,
) {
    send(core.as_ref(), session.clone(), app, Some(tool), None).await;
    close_when_quiet(core, session, app, QUIET);
}

/// `harness_say`: the user's prompt, a thought or the answer. After an answer the turn ends sooner.
pub(crate) async fn say(
    core: &Arc<dyn HarnessCore>,
    session: SessionId,
    app: &str,
    say: ExternalSay,
) {
    let quiet = if matches!(say, ExternalSay::Answer(_)) {
        AFTER_ANSWER
    } else {
        QUIET
    };
    bump(&session);
    send(core.as_ref(), session.clone(), app, None, Some(say)).await;
    close_when_quiet(core, session, app, quiet);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use harness_core_api::{ToolCallStatus, ToolContent};
    use serde_json::json;

    #[test]
    fn calls_show_in_progress_then_done_with_diffs() {
        let root = std::env::temp_dir();
        let args = json!({"path": "a.txt", "old_string": "x", "new_string": "y"});
        let title = || "edit_file a.txt".to_owned();
        let start = super::view(&root, "w1", "edit_file", title(), &args, None);
        assert_eq!(start.status, Some(ToolCallStatus::InProgress));
        assert!(start.content.is_empty() && start.raw_output.is_none());
        let done = super::view(&root, "w1", "edit_file", title(), &args, Some((true, "ok")));
        assert_eq!(done.kind.as_deref(), Some("edit"));
        assert_eq!(done.status, Some(ToolCallStatus::Completed));
        assert!(matches!(&done.content[0], ToolContent::Diff { new_text, .. } if new_text == "y"));
        assert!(done.locations[0].path.ends_with("a.txt"));
        let failed = super::view(
            &root,
            "w2",
            "run_command",
            "x".into(),
            &json!({}),
            Some((false, "no")),
        );
        assert_eq!(failed.status, Some(ToolCallStatus::Failed));
        assert!(super::cap(&"é".repeat(10), 5).ends_with('…'));
    }
}
