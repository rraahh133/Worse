//! The agents of the sidebar: personal agents and the members of the Orchestra team, their row menu and the dialog
//! that makes one. The hub owns them; this keeps the last answer and draws it.

use std::cell::RefCell;
use std::time::Duration;

use harness_core_api::{
    personal_member, team_member, ApiError, MemberRef, OrchestraRole, SubagentStatus,
};
use slint::{ComponentHandle, Model, Timer, Weak};

use super::{orchestra_agents, with_state, workspace_path};
use crate::core::{ChatCall, Command, FleetSession, MembersCall, Reply, Roster};
use crate::ui::{AppWindow, MemberRow, MembersUi, Pages, ShellUi};

mod dialog;

pub(crate) use dialog::models_changed;
use dialog::{choose_folder, edit, save};

/// A burst of session events reads the agents once.
const SETTLE: Duration = Duration::from_millis(120);

/// A subagent at work: its session, "run" or "turn" (waits for the user), and its task.
#[derive(Debug, Clone, PartialEq)]
struct Task {
    session: String,
    tone: &'static str,
    title: String,
}

#[derive(Default)]
struct Book {
    window: Option<Weak<AppWindow>>,
    roster: Roster,
    tasks: Vec<Task>,
    reload: Option<Timer>,
}

thread_local! {
    static BOOK: RefCell<Book> = RefCell::new(Book::default());
}

fn window() -> Option<AppWindow> {
    BOOK.with(|b| b.borrow().window.as_ref().and_then(Weak::upgrade))
}

/// Sends a call and runs `done` with its answer on the UI thread.
fn ask<T: Send + 'static>(
    call: impl FnOnce(Reply<T>) -> MembersCall,
    done: impl FnOnce(Result<T, ApiError>) + 'static,
) {
    let (reply, answer) = tokio::sync::oneshot::channel();
    super::send(Command::Chat(ChatCall::Members(call(reply))));
    let _ = slint::spawn_local(async move {
        done(answer.await.unwrap_or(Err(ApiError::ShutDown)));
    });
}

/// Reads the agents again soon: a chat, the team or an agent changed.
pub(crate) fn refresh() {
    BOOK.with(|b| {
        let timer = Timer::default();
        timer.start(slint::TimerMode::SingleShot, SETTLE, load);
        b.borrow_mut().reload = Some(timer);
    });
}

fn load() {
    ask(MembersCall::Load, |answer| match answer {
        Ok(roster) => {
            BOOK.with(|b| b.borrow_mut().roster = roster);
            // The chats of the agents leave the session list.
            super::refresh_session_rows();
            render();
        }
        Err(error) => eprintln!("the agents could not be read: {error}"),
    });
}

/// Whether `session` is a member's own chat: it has its row under the agents, so the session list leaves it out.
pub(super) fn owns(session: &str) -> bool {
    BOOK.with(|b| {
        b.borrow()
            .roster
            .members
            .chats
            .iter()
            .any(|c| !c.task && c.session_id.0 == session)
    })
}

/// The subagents that are at work now (`Event::Fleet`).
pub(super) fn fleet(list: &[FleetSession]) {
    let tasks: Vec<Task> = list
        .iter()
        .flat_map(|s| &s.subagents)
        .filter(|a| a.status.is_active())
        .map(|a| Task {
            session: a.session_id.0.clone(),
            tone: if a.status == SubagentStatus::NeedsApproval {
                "turn"
            } else {
                "run"
            },
            title: a.title.clone(),
        })
        .collect();
    let (changed, new) = BOOK.with(|b| {
        let mut b = b.borrow_mut();
        let new = tasks
            .iter()
            .any(|t| !b.tasks.iter().any(|old| old.session == t.session));
        let changed = b.tasks != tasks;
        b.tasks = tasks;
        (changed, new)
    });
    if new {
        // Which member the new task belongs to is in the hub.
        refresh();
    }
    if changed {
        // 延迟到下一帧：此时 bridge 的 STATE 仍被借用。
        Timer::single_shot(Duration::ZERO, render);
    }
}

fn rows(book: &Book, agents: &[(String, String, bool)]) -> (Vec<MemberRow>, Vec<MemberRow>) {
    let agent_name = |id: &str| {
        agents
            .iter()
            .find(|a| a.0 == id)
            .map_or_else(|| id.to_owned(), |a| a.1.clone())
    };
    let chat = |member: &str, task: bool| {
        book.roster
            .members
            .chats
            .iter()
            .find(|c| c.member == member && c.task == task)
            .map(|c| c.session_id.0.clone())
            .unwrap_or_default()
    };
    let personal = book.roster.members.personal.iter().map(|a| {
        let id = personal_member(&a.id);
        let agent = agent_name(a.agent.as_str());
        MemberRow {
            name: a.name.as_str().into(),
            avatar: a.avatar.as_str().into(),
            note: first_line(&a.instructions).unwrap_or(&agent).into(),
            session: chat(&id, false).into(),
            agent: agent.as_str().into(),
            id: id.into(),
            ..MemberRow::default()
        }
    });
    let team = book
        .roster
        .team
        .iter()
        .filter(|n| n.role != OrchestraRole::Orchestrator);
    let team = team.map(|n| {
        let id = team_member(&n.id);
        let agent = agent_name(n.agent.as_str());
        let task = chat(&id, true);
        let busy = book.tasks.iter().find(|t| t.session == task);
        MemberRow {
            name: if n.name.is_empty() { &agent } else { &n.name }.into(),
            avatar: n.avatar.as_str().into(),
            note: busy
                .map(|t| t.title.clone())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| crate::orchestra::headline_for(&n.instructions, n.role))
                .into(),
            session: chat(&id, false).into(),
            task: task.as_str().into(),
            task_tone: busy.map_or("", |t| t.tone).into(),
            agent: agent.as_str().into(),
            id: id.into(),
        }
    });
    (personal.collect(), team.collect())
}

fn first_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).find(|l| !l.is_empty())
}

fn render() {
    let Some(window) = window() else {
        return;
    };
    let agents = orchestra_agents();
    let (personal, team) = BOOK.with(|b| rows(&b.borrow(), &agents));
    let ui = window.global::<MembersUi>();
    // Rows that did not change keep their elements (hover, focus).
    crate::orchestra::sync(&ui.get_personal(), personal, |m| ui.set_personal(m));
    crate::orchestra::sync(&ui.get_team(), team, |m| ui.set_team(m));
}

fn row(ui: &MembersUi<'_>, id: &str) -> Option<MemberRow> {
    ui.get_personal()
        .iter()
        .chain(ui.get_team().iter())
        .find(|r| r.id == id)
}

/// Shows a session in the chat pane.
fn show(session: &str) {
    if let Some(window) = window() {
        window.global::<Pages>().invoke_close();
    }
    super::open_session(session);
}

/// Shows the member's own chat, made first when it has none (or when `fresh`).
fn open_chat(member: String, fresh: bool) {
    let workspace = workspace_path();
    ask(
        |reply| MembersCall::Open {
            member,
            workspace,
            fresh,
            reply,
        },
        |answer| match answer {
            Ok(session) => {
                refresh();
                show(&session);
            }
            Err(error) => with_state(|s| s.window.set_error_text(error.to_string().into())),
        },
    );
}

/// A click on the row: the task it works on, else its own chat.
fn open(ui: &MembersUi<'_>, id: &str) {
    let Some(row) = row(ui, id) else {
        return;
    };
    if !row.task_tone.is_empty() {
        show(&row.task);
    } else if row.session.is_empty() {
        open_chat(id.to_owned(), false);
    } else {
        show(&row.session);
    }
}

fn remove(id: &str) {
    if let Some(MemberRef::Personal(id)) = MemberRef::parse(id) {
        ask(
            |reply| MembersCall::Delete(id.to_owned(), reply),
            |answer| {
                if let Err(error) = answer {
                    with_state(|s| s.window.set_error_text(error.to_string().into()));
                }
                refresh();
            },
        );
    }
}

fn action(window: &AppWindow, id: &str, what: &str) {
    match (what, MemberRef::parse(id)) {
        ("open", _) => {
            // The menu names the chat, so a running task does not take its place.
            let session = row(&window.global::<MembersUi>(), id).map(|r| r.session);
            match session {
                Some(session) if !session.is_empty() => show(&session),
                Some(_) => open_chat(id.to_owned(), false),
                None => {}
            }
        }
        ("fresh", _) => open_chat(id.to_owned(), true),
        ("task", _) => {
            if let Some(row) = row(&window.global::<MembersUi>(), id) {
                show(&row.task);
            }
        }
        ("edit", Some(MemberRef::Personal(id))) => edit(window, id),
        ("edit", Some(MemberRef::Team(node))) => team_sheet(window, node),
        ("add-team", _) => team_sheet(window, ""),
        ("remove", _) => remove(id),
        _ => {}
    }
}

/// Settings › Orchestra with the sheet of `node` open ("" = a new helper).
fn team_sheet(window: &AppWindow, node: &str) {
    window
        .global::<ShellUi>()
        .invoke_open_settings("orchestra".into());
    crate::orchestra::open_at(node);
}

pub(super) fn wire(window: &AppWindow) {
    BOOK.with(|b| b.borrow_mut().window = Some(window.as_weak()));
    let ui = window.global::<MembersUi>();
    let with = |f: fn(&AppWindow)| {
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                f(&window);
            }
        }
    };
    ui.on_create(with(|w| edit(w, "")));
    ui.on_save(with(save));
    ui.on_choose_folder(with(choose_folder));
    ui.on_draft_changed(with(models_changed));
    let weak = window.as_weak();
    ui.on_open(move |id| {
        if let Some(window) = weak.upgrade() {
            open(&window.global::<MembersUi>(), &id);
        }
    });
    let weak = window.as_weak();
    ui.on_action(move |id, what| {
        if let Some(window) = weak.upgrade() {
            action(&window, &id, &what);
        }
    });
}

#[cfg(test)]
mod tests;
