//! Subagents and background tasks of every extra chat together, for the Overview's Subagents and Background
//! tasks lists (the rows themselves ride on each `PeekView.procs`).

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::with_window;
use crate::bridge::PaneProcsData;
use crate::core::Command;
use crate::ui::{GridUi, PaneProcs, PeekView};

/// An extra chat's subagents and background tasks, as its widget and the Overview read them.
pub(super) fn procs(p: &PaneProcsData) -> PaneProcs {
    PaneProcs {
        subagents: p.subagents,
        subagents_running: p.subagents_running,
        tasks: p.tasks,
        tasks_running: p.tasks_running,
        lines: ModelRc::new(VecModel::from(
            p.lines
                .iter()
                .map(|l| SharedString::from(l.as_str()))
                .collect::<Vec<_>>(),
        )),
        subagent_rows: list(&p.subagent_rows),
        subagent_active_rows: list(&p.subagent_active_rows),
        task_rows: list(&p.task_rows),
    }
}

fn list<T: Clone + 'static>(rows: &[T]) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows.to_vec()))
}

pub(super) fn wire(ui: &GridUi<'_>) {
    ui.on_stop_pane_task(|session: SharedString, id: SharedString| {
        if !session.is_empty() {
            crate::bridge::send(Command::StopBackgroundTask {
                session: session.to_string(),
                id: id.to_string(),
            });
        }
    });
}

/// Sets the totals the Overview shows from the extra chats' views.
pub(super) fn totals(views: &[PeekView]) {
    let sum = |f: fn(&PeekView) -> i32| views.iter().map(f).fold(0i32, i32::saturating_add);
    let subagents = sum(|v| v.procs.subagents);
    let subagents_running = sum(|v| v.procs.subagents_running);
    let tasks = sum(|v| v.procs.tasks);
    let tasks_running = sum(|v| v.procs.tasks_running);
    with_window(|w| {
        let ui = w.global::<GridUi>();
        ui.set_other_subagents(subagents);
        ui.set_other_subagents_running(subagents_running);
        ui.set_other_tasks(tasks);
        ui.set_other_tasks_running(tasks_running);
    });
}
