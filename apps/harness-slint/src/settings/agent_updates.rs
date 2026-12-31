//! Settings › Agent updates (`docs/plans/acp-updates.md`). The hub owns versions, updates and old copies; this
//! module mirrors its list into `AgentUpdatesUi` and sends what the user asks for.

use harness_core_api::agent_store::{AgentUpdate, AgentUpdateState, AgentUpdates, OldAgentCopy};
use harness_core_api::AgentStoreOp;
use slint::{ComponentHandle, SharedString};

use super::{model, with_state};
use crate::ui::{AgentUpdateRow, AgentUpdatesUi, AppWindow, OldCopyRow};

fn send(op: AgentStoreOp) {
    crate::bridge::send(crate::core::Command::AgentStore(op));
}

/// The page was opened: ask for the list as it is now.
pub(super) fn open() {
    send(AgentStoreOp::Updates);
}

pub(super) fn wire(window: &AppWindow) {
    let ui = window.global::<AgentUpdatesUi>();
    ui.on_check(|| {
        with_state(|s| s.window.global::<AgentUpdatesUi>().set_checking(true));
        send(AgentStoreOp::CheckUpdates);
    });
    ui.on_update(|id| {
        send(AgentStoreOp::Update {
            id: (!id.is_empty()).then(|| harness_core_api::AgentId::new(id.to_string())),
        });
    });
    ui.on_remove_old(|| {
        with_state(|s| s.window.global::<AgentUpdatesUi>().set_removing(true));
        send(AgentStoreOp::RemoveOldCopies);
    });
}

/// The list from the hub, or why it could not be read.
pub fn event(result: Result<Box<AgentUpdates>, String>) {
    with_state(|s| {
        let ui = s.window.global::<AgentUpdatesUi>();
        match result {
            Ok(updates) => show(&ui, &updates),
            Err(error) => {
                ui.set_checking(false);
                ui.set_removing(false);
                ui.set_error(error.into());
            }
        }
    });
}

fn show(ui: &AgentUpdatesUi<'_>, updates: &AgentUpdates) {
    let text = |value: &Option<String>| SharedString::from(value.as_deref().unwrap_or_default());
    ui.set_loaded(true);
    ui.set_checking(updates.checking);
    ui.set_error(text(&updates.error));
    ui.set_checked(updates.last_check.map(ago).unwrap_or_default().into());
    ui.set_outdated(
        i32::try_from(
            updates
                .agents
                .iter()
                .filter(|a| a.state == AgentUpdateState::Available)
                .count(),
        )
        .unwrap_or(i32::MAX),
    );
    ui.set_agents(model(updates.agents.iter().map(row).collect()));
    ui.set_removing(updates.remove_old && !updates.old.is_empty() && updates.old_error.is_none());
    ui.set_old_error(text(&updates.old_error));
    let lines: Vec<String> = updates.old.iter().map(old_line).collect();
    ui.set_old_lines(lines.join("\n").into());
    ui.set_old(model(
        updates
            .old
            .iter()
            .map(|o| OldCopyRow {
                name: o.name.clone().into(),
                version: text(&o.version),
                place: o.place.clone().into(),
            })
            .collect(),
    ));
}

fn row(agent: &AgentUpdate) -> AgentUpdateRow {
    let text = |value: &Option<String>| SharedString::from(value.as_deref().unwrap_or_default());
    AgentUpdateRow {
        id: agent.id.0.clone().into(),
        name: agent.name.clone().into(),
        installed: text(&agent.installed),
        latest: text(&agent.latest),
        state: match agent.state {
            AgentUpdateState::Unchecked => "unchecked",
            AgentUpdateState::UpToDate => "current",
            AgentUpdateState::Available => "available",
            AgentUpdateState::Working => "working",
            AgentUpdateState::Waiting => "waiting",
            AgentUpdateState::Failed => "failed",
            AgentUpdateState::Manual => "manual",
            AgentUpdateState::NotInstalled => "missing",
        }
        .into(),
        detail: text(&agent.detail),
        place: text(&agent.place),
        source: agent.source.clone().into(),
    }
}

/// One line of the question: which install goes, and from where.
fn old_line(old: &OldAgentCopy) -> String {
    match &old.version {
        Some(version) => format!("{} {version}, {}", old.name, old.place),
        None => format!("{}, {}", old.name, old.place),
    }
}

fn ago(at: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    since((now - at).max(0) / 60)
}

fn since(minutes: i64) -> String {
    match minutes {
        0 => "just now".into(),
        1 => "1 minute ago".into(),
        m if m < 120 => format!("{m} minutes ago"),
        m if m < 48 * 60 => format!("{} hours ago", m / 60),
        m => format!("{} days ago", m / (24 * 60)),
    }
}

#[cfg(test)]
mod tests {
    use super::{old_line, since, OldAgentCopy};

    #[test]
    fn the_question_names_the_agent_and_its_place() {
        let mut old = OldAgentCopy {
            name: "Codex".into(),
            version: Some("2.8.0".into()),
            place: "/npm".into(),
        };
        assert_eq!(old_line(&old), "Codex 2.8.0, /npm");
        old.version = None;
        assert_eq!(old_line(&old), "Codex, /npm");
    }

    #[test]
    fn the_last_check_reads_as_time() {
        assert_eq!(since(0), "just now");
        assert_eq!(since(1), "1 minute ago");
        assert_eq!(since(119), "119 minutes ago");
        assert_eq!(since(150), "2 hours ago");
        assert_eq!(since(3 * 24 * 60), "3 days ago");
    }
}
