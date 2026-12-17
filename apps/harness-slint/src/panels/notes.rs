//! Overview panel "Notes": the working notes of the session shown in the chat
//! (`harness_agent_hub::session_notes`, the same file the agent writes through `session_notes_write`).
//! A UI timer watches the file's modification time; the notes are a few KB, so reading them is cheap.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use harness_agent_hub::session_notes;
use slint::{ComponentHandle, SharedString, Timer, TimerMode};

use crate::ui::{AppWindow, PanelNotes};

const POLL: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct Seen {
    session: Option<String>,
    modified: Option<SystemTime>,
}

thread_local! {
    static TIMER: RefCell<Option<Timer>> = const { RefCell::new(None) };
    static SEEN: RefCell<Seen> = RefCell::new(Seen::default());
}

fn home() -> PathBuf {
    crate::startup::harness_home()
}

fn session() -> Option<String> {
    super::with_hub(|hub| hub.active_session.as_ref().map(|s| s.as_str().to_owned()))
}

fn ago(modified: SystemTime) -> String {
    let secs = SystemTime::now()
        .duration_since(modified)
        .map_or(0, |d| d.as_secs());
    match secs {
        0..=59 => "updated just now".into(),
        60..=3599 => format!("updated {} min ago", secs / 60),
        3600..=86_399 => format!("updated {} h ago", secs / 3600),
        _ => format!("updated {} d ago", secs / 86_400),
    }
}

/// Timer tick: picks up another session or a newer notes file.
fn refresh(notes: &PanelNotes<'_>) {
    let session = session();
    notes.set_has_session(session.is_some());
    let Some(id) = session else {
        SEEN.with(|s| *s.borrow_mut() = Seen::default());
        notes.set_text(SharedString::new());
        notes.set_updated(SharedString::new());
        notes.set_editing(false);
        return;
    };
    let modified = session_notes::path(&home(), &id)
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    let (switched, changed) = SEEN.with(|s| {
        let mut seen = s.borrow_mut();
        let switched = seen.session.as_deref() != Some(id.as_str());
        let changed = switched || seen.modified != modified;
        seen.session = Some(id.clone());
        seen.modified = modified;
        (switched, changed)
    });
    if switched {
        notes.set_editing(false);
        notes.set_error(SharedString::new());
    }
    notes.set_updated(modified.map(ago).unwrap_or_default().into());
    if changed {
        notes.set_text(session_notes::read(&home(), &id).trim_end().into());
    }
}

/// Wires the panel callbacks and starts the watcher (UI thread, once).
pub(super) fn install(window: &AppWindow) {
    let notes = window.global::<PanelNotes>();
    let weak = window.as_weak();
    notes.on_edit(move || {
        if let Some(w) = weak.upgrade() {
            let notes = w.global::<PanelNotes>();
            notes.set_draft(notes.get_text());
            notes.set_error(SharedString::new());
            notes.set_editing(true);
        }
    });
    let weak = window.as_weak();
    notes.on_save(move || {
        let (Some(w), Some(id)) = (weak.upgrade(), session()) else {
            return;
        };
        let notes = w.global::<PanelNotes>();
        match session_notes::write(&home(), &id, &notes.get_draft()) {
            Ok(()) => {
                notes.set_editing(false);
                notes.set_error(SharedString::new());
                refresh(&notes);
            }
            Err(error) => notes.set_error(error.into()),
        }
    });
    notes.on_reveal(|| {
        use harness_platform::PathRevealer as _;
        if let Some(path) = session().and_then(|id| session_notes::path(&home(), &id).ok()) {
            let _ = harness_platform::desktop::SystemPathRevealer::new().reveal(&path);
        }
    });
    let weak = window.as_weak();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, POLL, move || {
        if let Some(w) = weak.upgrade() {
            refresh(&w.global::<PanelNotes>());
        }
    });
    TIMER.with(|t| *t.borrow_mut() = Some(timer));
}
