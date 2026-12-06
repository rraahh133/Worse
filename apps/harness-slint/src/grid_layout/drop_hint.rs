//! OS files dragged over the window in the widget grid: the chat widget they will be attached to lights up
//! (`GridUi.drop-id`) instead of a hint over the whole window. The target follows the same rule as the drop
//! itself (`chat::wire`): the extra chat widget under the pointer, else the main chat.
//!
//! winit sends no pointer moves while the OS drags files, so the pointer is polled while the drag lasts.

use std::time::Duration;

use slint::{ComponentHandle, Model, SharedString, Timer, TimerMode};

use super::with_window;
use crate::ui::GridUi;

/// The main chat widget's id.
const MAIN_CHAT: &str = "chat";

thread_local! {
    static POLL: Timer = Timer::default();
}

/// The drag of OS files over the window started (`on`) or ended.
pub fn track(on: bool) {
    POLL.with(|timer| {
        if on {
            update();
            timer.start(TimerMode::Repeated, Duration::from_millis(60), update);
        } else {
            timer.stop();
            with_window(|w| w.global::<GridUi>().set_drop_id(SharedString::new()));
        }
    });
}

fn update() {
    with_window(|w| {
        let grid = w.global::<GridUi>();
        let target = crate::workarea::cursor_in_window(w.window())
            .and_then(|(x, y)| pane_cell_at(&grid, x, y))
            .or_else(|| {
                grid.get_widgets()
                    .iter()
                    .any(|c| c.id == MAIN_CHAT)
                    .then(|| MAIN_CHAT.to_owned())
            })
            .unwrap_or_default();
        if grid.get_drop_id() != target.as_str() {
            grid.set_drop_id(target.into());
        }
    });
}

/// Cell id of the extra chat widget (with a session) at window point (`x`, `y`).
fn pane_cell_at(grid: &GridUi<'_>, x: f32, y: f32) -> Option<String> {
    let session = super::pane_at(grid, x, y)?;
    grid.get_peeks()
        .iter()
        .find(|p| p.session == session.as_str())
        .map(|p| p.cell.id.to_string())
}
