//! `computer_task`: the chat agent hands one on-screen goal to a fast executor (Orchestra › Machine mode
//! executor, Claude Code with Haiku by default) that runs the clicks and typing with the harness-computer
//! tools, so the chat keeps its own model while each screen step costs a fast model's turn.

use super::{delegation::run, json, store, task_text, Arc, Hub, Value};

/// Most screen actions one goal may take before the executor stops and reports.
const MAX_ACTIONS: u32 = 25;

pub(super) async fn computer_task(
    hub: &Arc<Hub>,
    parent: &store::SessionRow,
    args: &Value,
    closed: impl std::future::Future<Output = ()>,
) -> Result<Value, String> {
    if !hub.ctx.machine.is_on(parent.id.as_str()) {
        return Err(
            "Machine mode is off for this chat, so the computer cannot be controlled; ask the user to turn it on"
                .into(),
        );
    }
    let goal = task_text(args, "goal")?;
    let task = brief(&goal);
    let title: String = format!("Computer: {}", goal.lines().next().unwrap_or_default())
        .chars()
        .take(60)
        .collect();
    let mut request = json!({"task": task, "title": title});
    if let Some(id) = args["session_id"].as_str().filter(|s| !s.trim().is_empty()) {
        request["session_id"] = json!(id.trim());
    }
    let executor = hub.ctx.config.delegation.executor();
    run(hub, parent, &request, closed, Some(executor)).await
}

fn brief(goal: &str) -> String {
    format!(
        "[Harness computer task] You are the hands of another agent. Reach this goal on the screen with the \
harness-computer tools only:\n\n{goal}\n\nHow to work:\n- Start apps, URLs and files with `open`; find buttons, \
links and fields with `elements` (`filter` narrows the list) and click them with `mark: N` instead of guessing \
pixels from the image. If you can read images, `elements` with `image: true` shows the numbers on the screen; \
if you cannot, the numbered list alone is enough.\n- Batch \
predictable steps with `actions`; every action returns the screen, so do not take extra screenshots.\n- Do not \
edit files, run shell commands or ask questions. Stop after about {MAX_ACTIONS} actions, or as soon as you are \
stuck (a login, a captcha, a choice the goal does not settle).\n\nWhen you stop, reply in at most three \
sentences: what you did, what the screen shows now, and what is left undone (if anything)."
    )
}

#[cfg(test)]
mod tests {
    use super::brief;

    #[test]
    fn brief_carries_the_goal_and_the_limits() {
        let text = brief("open Edge and search for cats");
        assert!(text.contains("open Edge and search for cats"));
        assert!(text.contains("mark: N"));
        assert!(text.contains("25 actions"));
    }
}
