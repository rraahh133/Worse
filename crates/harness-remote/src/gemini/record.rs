//! Web tool calls go into the transcript of the chat open in Harness (`HarnessCore::record_external_tool`,
//! API 0.34.0): the user sees what `ChatGPT` / `Gemini` did there, edits show as diffs, and the chat's next
//! agent gets the calls in its catch-up like any earlier turn.

use std::path::Path;
use std::time::Duration;

use harness_core_api::{
    ExternalToolCall, HarnessCore, SessionId, ToolCallStatus, ToolCallView, ToolContent,
    ToolLocation,
};
use serde_json::Value;

use super::files::{inside, str_arg};

/// Calls that change or run something, or read the project: worth a line in the chat.
const RECORDED: [&str; 10] = [
    "read_file",
    "list_dir",
    "search",
    "write_file",
    "edit_file",
    "run_command",
    "command_output",
    "start_agent",
    "memory_add",
    "session_notes_write",
];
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

/// The ACP-style view of one web call.
pub(crate) fn view(
    root: &Path,
    name: &str,
    title: String,
    args: &Value,
    ok: bool,
    text: &str,
) -> ToolCallView {
    let path = str_arg(args, "path").and_then(|p| inside(root, p).ok());
    let path = path.map(|p| p.to_string_lossy().into_owned());
    let mut content = Vec::new();
    if ok {
        if let (Some(path), "edit_file" | "write_file") = (&path, name) {
            let new_text = str_arg(args, "new_string").or_else(|| str_arg(args, "content"));
            content.push(ToolContent::Diff {
                path: path.clone(),
                old_text: str_arg(args, "old_string").map(str::to_owned),
                new_text: new_text.unwrap_or_default().to_owned(),
            });
        }
    }
    content.push(ToolContent::Text {
        text: cap(text, OUTPUT_MAX),
    });
    ToolCallView {
        tool_call_id: format!(
            "web-{}",
            super::oauth::random_token()
                .chars()
                .take(12)
                .collect::<String>()
        ),
        title,
        kind: Some(kind(name).into()),
        status: Some(if ok {
            ToolCallStatus::Completed
        } else {
            ToolCallStatus::Failed
        }),
        raw_input: Some(cap(&args.to_string(), INPUT_MAX)),
        content,
        locations: path
            .map(|path| ToolLocation { path, line: None })
            .into_iter()
            .collect(),
        raw_output: Some(cap(text, OUTPUT_MAX)),
    }
}

/// True when a finished call belongs in the chat: not a lookup, and not one still waiting for approval.
pub(crate) fn wanted(name: &str, text: &str) -> bool {
    // 等待批准的调用还没发生，不写进聊天记录。
    RECORDED.contains(&name) && !text.starts_with("NEEDS APPROVAL")
}

/// Records the call in `session` (the open chat). Best effort: a busy chat or a slow hub skips it.
pub(crate) async fn tool(
    core: &dyn HarnessCore,
    session: SessionId,
    app: &str,
    tool: ToolCallView,
) {
    let call = ExternalToolCall {
        session_id: session,
        source: app.to_owned(),
        tool,
    };
    let _ = tokio::time::timeout(Duration::from_secs(3), core.record_external_tool(call)).await;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use harness_core_api::{ToolCallStatus, ToolContent};
    use serde_json::json;

    #[test]
    fn edits_carry_a_diff_and_waiting_calls_stay_out() {
        let root = std::env::temp_dir();
        let args = json!({"path": "a.txt", "old_string": "x", "new_string": "y"});
        let view = super::view(
            &root,
            "edit_file",
            "edit_file a.txt".into(),
            &args,
            true,
            "ok",
        );
        assert_eq!(view.kind.as_deref(), Some("edit"));
        assert_eq!(view.status, Some(ToolCallStatus::Completed));
        assert!(matches!(&view.content[0], ToolContent::Diff { new_text, .. } if new_text == "y"));
        assert!(view.locations[0].path.ends_with("a.txt"));
        assert!(super::wanted("run_command", "exit code: 0"));
        assert!(!super::wanted(
            "run_command",
            "NEEDS APPROVAL: this command …"
        ));
        assert!(!super::wanted("get_context", "…"));
        assert!(super::cap(&"é".repeat(10), 5).ends_with('…'));
    }
}
