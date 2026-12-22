//! Compose mode of the overlay pill: the sidebar's Control computer button opens it with a text field above
//! every window; Enter turns Machine mode on for the open chat and sends the line there.

use std::cell::Cell;

use slint::ComponentHandle;

use super::{ensure, native, AppWindow, ScreenUi, OVERLAY, PREPARED};

thread_local! {
    /// The pill shows the text field.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// The pill took focus (retried until the native window exists).
    static FOCUSED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn active() -> bool {
    ACTIVE.get()
}

/// Opens the pill with an empty text field and gives it the keyboard.
pub(super) fn open(app: &AppWindow) {
    if super::WATCH.with(|cell| cell.borrow().off) {
        return;
    }
    let created = match ensure(app) {
        Ok(created) => created,
        Err(error) => {
            eprintln!("harness-slint: machine overlay unavailable: {error}");
            return;
        }
    };
    ACTIVE.set(true);
    FOCUSED.set(false);
    let screen = app.global::<ScreenUi>();
    OVERLAY.with(|cell| {
        let slot = cell.borrow();
        let Some(overlay) = slot.as_ref() else {
            return;
        };
        overlay.set_agent(screen.get_agent());
        overlay.set_agent_name(screen.get_agent_name());
        overlay.set_note(slint::SharedString::new());
        overlay.set_draft(slint::SharedString::new());
        overlay.set_composing(true);
        if created {
            if let Err(error) = overlay.show() {
                eprintln!("harness-slint: machine overlay show failed: {error}");
            }
        }
    });
    tick();
}

/// While composing: finishes the Win32 setup and takes focus once the native window exists.
pub(super) fn tick() {
    if !ACTIVE.get() || FOCUSED.get() {
        return;
    }
    OVERLAY.with(|cell| {
        if let Some(overlay) = cell.borrow().as_ref() {
            if !PREPARED.get() {
                PREPARED.set(native::prepare(overlay.window()));
            }
            FOCUSED.set(native::activatable(overlay.window(), true));
        }
    });
}

/// Enter or the send button: the line goes to the open chat with Machine mode on.
pub(super) fn submit(text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    match crate::bridge::control_computer(text.to_owned()) {
        Ok(()) => close(),
        Err(note) => OVERLAY.with(|cell| {
            if let Some(overlay) = cell.borrow().as_ref() {
                overlay.set_note(note.into());
            }
        }),
    }
}

/// Escape, the close button or a sent line: back to the status pill (shown again by the next action).
pub(super) fn close() {
    ACTIVE.set(false);
    FOCUSED.set(false);
    OVERLAY.with(|cell| {
        if let Some(overlay) = cell.borrow().as_ref() {
            overlay.set_composing(false);
            overlay.set_draft(slint::SharedString::new());
            native::activatable(overlay.window(), false);
            native::set_visible(overlay.window(), false);
        }
    });
}
