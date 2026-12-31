//! The adapter's "Task stopped by user" line: a client that takes no `notice` updates gets it as a quoted
//! agent message holding the whole command of the task.

use serde_json::Value;

use crate::journal::clip;

const STOPPED: &str = "> **Task stopped by user:** ";
/// Characters of a command shown in the chat; the Background tasks list has the rest.
const COMMAND_MAX: usize = 100;

/// The first line of a task's command, clipped to fit about one line of the chat.
pub(super) fn short_command(command: &str) -> String {
    let command = command.trim();
    let first = command.lines().next().unwrap_or_default().trim_end();
    let short = clip(first, COMMAND_MAX);
    if first.len() < command.len() && !short.ends_with('…') {
        return format!("{short} …");
    }
    short
}

/// The chat text for a stopped-task message, or `None` when `update` is any other message.
pub(in crate::session) fn stopped_task(update: &Value) -> Option<String> {
    if update.get("sessionUpdate")?.as_str()? != "agent_message_chunk" {
        return None;
    }
    let command = update
        .pointer("/content/text")?
        .as_str()?
        .trim()
        .strip_prefix(STOPPED)?;
    Some(format!("\n\n{STOPPED}{}\n\n", short_command(command)))
}

#[cfg(test)]
mod tests {
    use super::{short_command, stopped_task};
    use serde_json::json;

    fn message(text: &str) -> serde_json::Value {
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})
    }

    #[test]
    fn a_stopped_task_keeps_one_short_line_of_its_command() {
        let long =
            message("\n\n> **Task stopped by user:** cd /d/x; ls\n> cargo test\n> echo done.\n\n");
        assert_eq!(
            stopped_task(&long).as_deref(),
            Some("\n\n> **Task stopped by user:** cd /d/x; ls …\n\n")
        );
        assert_eq!(short_command("npm test."), "npm test.");
        assert_eq!(short_command(&"é".repeat(300)).chars().count(), 101);
    }

    #[test]
    fn other_messages_are_left_alone() {
        assert!(stopped_task(&message("> **Notice:** hello")).is_none());
        assert!(stopped_task(&message("The > **Task stopped by user:** line")).is_none());
        assert!(stopped_task(&json!({"sessionUpdate": "tool_call"})).is_none());
    }
}
