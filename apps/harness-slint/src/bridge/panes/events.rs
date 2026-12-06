//! Which events an extra chat takes (`event_session`), and the subagents and background tasks of its session,
//! shown on the Overview's "Other chats" cards and in its Subagents / Background tasks lists.
//!
//! 修复：Overview 只显示主聊天的子代理和后台任务；额外聊天的会话在跑的进程看不到。现在每个额外聊天都记下自己的。

use super::{Event, UiState};
use crate::ui::{BackgroundTaskRow, SubagentRow};

/// Subagents and background tasks of an extra chat's session.
#[derive(Clone, Default, PartialEq)]
pub struct Procs {
    pub subagents: i32,
    pub subagents_running: i32,
    pub tasks: i32,
    pub tasks_running: i32,
    /// One line per running subagent ("Codex · fix the tests") and running background task.
    pub lines: Vec<String>,
    /// Full rows, like the main chat's `ChatUi.subagents` / `ChatUi.background-tasks`.
    pub subagent_rows: Vec<SubagentRow>,
    /// `subagent_rows` that are running or waiting for approval (the Overview's default view).
    pub subagent_active_rows: Vec<SubagentRow>,
    pub task_rows: Vec<BackgroundTaskRow>,
    /// The two halves of `lines`, kept apart so either event replaces only its own.
    subagent_lines: Vec<String>,
    task_lines: Vec<String>,
}

fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

impl Procs {
    fn join(&mut self) {
        self.lines = self
            .subagent_lines
            .iter()
            .chain(&self.task_lines)
            .cloned()
            .collect();
    }
}

/// Session an event belongs to, for the kinds an extra chat shows.
pub(super) fn event_session(event: &Event) -> Option<&str> {
    match event {
        Event::SessionOpened { session, .. } => Some(&session.id),
        Event::ItemAdded { session, .. }
        | Event::TextDelta { session, .. }
        | Event::TurnEnded { session, .. }
        | Event::ToolUpdated { session, .. }
        | Event::ToolTitle { session, .. }
        | Event::ToolDetail { session, .. }
        | Event::Thought { session, .. }
        | Event::PermissionRequested { session, .. }
        | Event::PermissionChoices { session, .. }
        | Event::PermissionCleared { session, .. }
        | Event::Sticky { session, .. }
        | Event::Running { session, .. }
        | Event::Queue { session, .. }
        | Event::Paused { session, .. }
        | Event::Usage { session, .. }
        | Event::Subagents { session, .. }
        | Event::BackgroundTasks { session, .. }
        | Event::SessionOptions { session, .. } => Some(session),
        _ => None,
    }
}

/// Applies `Event::Subagents` / `Event::BackgroundTasks` of the pane's session to its `procs`.
pub(super) fn apply(state: &UiState, procs: &mut Procs, event: &Event) {
    match event {
        Event::Subagents { items, .. } => {
            let running: Vec<_> = items.iter().filter(|s| s.status.is_active()).collect();
            procs.subagents = count(items.len());
            procs.subagents_running = count(running.len());
            procs.subagent_lines = running
                .iter()
                .map(|s| {
                    let what = if s.title.is_empty() {
                        &s.activity
                    } else {
                        &s.title
                    };
                    format!("{} · {}", state.agent_name(s.agent.as_str()), what.trim())
                })
                .collect();
            procs.subagent_rows = items
                .iter()
                .map(|s| SubagentRow {
                    agent_name: state.agent_name(s.agent.as_str()).as_str().into(),
                    ..crate::bridge::turns::subagent_row(s)
                })
                .collect();
            procs.subagent_active_rows = items
                .iter()
                .zip(&procs.subagent_rows)
                .filter(|(s, _)| s.status.is_active())
                .map(|(_, row)| row.clone())
                .collect();
        }
        Event::BackgroundTasks { tasks, .. } => {
            let running: Vec<_> = tasks.iter().filter(|t| t.is_running()).collect();
            procs.tasks = count(tasks.len());
            procs.tasks_running = count(running.len());
            procs.task_lines = running
                .iter()
                .map(|t| {
                    if t.description.is_empty() {
                        t.name.clone()
                    } else {
                        format!("{} · {}", t.name, t.description.trim())
                    }
                })
                .collect();
            procs.task_rows = tasks
                .iter()
                .map(crate::bridge::turns::background_row)
                .collect();
        }
        _ => return,
    }
    procs.join();
}
