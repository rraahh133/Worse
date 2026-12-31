//! Chat widgets on the grid: the main chat ("chat", slot 1) shows the open session and is fully interactive;
//! the extra ones ("chat2", "chat3", …) are each pinned to a session and show its tail read-only.
//! A slot's colour (`GridUi.slot-color`) marks the widget and the session row it shows.

use std::sync::OnceLock;

use super::layout::{self, Cell, COLS, ROWS};

/// Highest extra chat slot: one per grid cell, so only the grid's free room limits extra chats.
const LAST: i32 = COLS * ROWS + 1;

/// Extra chat widget ids ("chat2".."chat145"), in the order they are handed out.
pub(super) fn extras() -> &'static [&'static str] {
    static IDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    IDS.get_or_init(|| {
        (2..=LAST)
            .map(|n| &*Box::leak(format!("chat{n}").into_boxed_str()))
            .collect()
    })
}

/// The static id of an extra chat widget ("chat7"), if `id` is one.
pub(super) fn extra(id: &str) -> Option<&'static str> {
    let index = usize::try_from(number(id) - 2).ok()?;
    extras().get(index).copied()
}

/// Slot number of a widget id: 1 the main chat, 2.. an extra chat, 0 any other widget.
pub(super) fn number(id: &str) -> i32 {
    if id == "chat" {
        return 1;
    }
    // 修复：额外聊天组件原来最多 3 个（chat2..chat4）；现在只受网格空位限制。
    id.strip_prefix("chat")
        .filter(|n| !n.starts_with('0'))
        .and_then(|n| n.parse::<i32>().ok())
        .filter(|n| (2..=LAST).contains(n))
        .unwrap_or(0)
}

/// The next extra chat id not on the grid.
pub(super) fn free_slot(cells: &[Cell]) -> Option<&'static str> {
    extras()
        .iter()
        .copied()
        .find(|id| cells.iter().all(|c| c.id != *id))
}

/// Widget covering grid cell (col, row).
pub(super) fn at(cells: &[Cell], col: i32, row: i32) -> Option<&Cell> {
    cells
        .iter()
        .find(|c| (c.col..c.col + c.w).contains(&col) && (c.row..c.row + c.h).contains(&row))
}

/// Pins `session` to the extra chat `id`, unpinning it from any other extra chat first.
pub(super) fn pin(cells: &mut [Cell], id: &str, session: &str) {
    for cell in cells.iter_mut() {
        if cell.pin == session {
            cell.pin.clear();
        }
    }
    if let Some(cell) = cells.iter_mut().find(|c| c.id == id) {
        session.clone_into(&mut cell.pin);
    }
}

/// The main chat now shows `opened`: an extra chat that had it pinned gets `previous` instead (the two
/// swap places), or nothing. Returns whether a pin changed.
pub(super) fn swap_in(cells: &mut [Cell], opened: &str, previous: Option<&str>) -> bool {
    let Some(cell) = cells.iter_mut().find(|c| c.pin == opened) else {
        return false;
    };
    previous
        .filter(|p| *p != opened)
        .unwrap_or_default()
        .clone_into(&mut cell.pin);
    true
}

/// What a session dropped on the grid at (col, row) does.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Drop {
    /// Open it in the main chat.
    Main,
    /// It went into an extra chat (pinned there): ask for its tail.
    Pinned,
    /// The main chat's session was dropped on an extra chat showing this other session: the two swap places
    /// (the main chat opens it; `session_opened` pins the main chat's session where it was).
    Swap(String),
    /// The main chat's session moved into an extra chat that had none: the main chat starts a new draft.
    Moved,
    /// Refused; the text is the toast.
    Refused(&'static str),
}

pub(super) const NO_SLOT: &str =
    "No room for another chat widget: close one or drop on an existing chat.";
const NO_ROOM: &str = "No room there: drop the session on an empty spot or a chat.";

// 修复：主聊天里的会话拖到另一个聊天组件时被拒绝（“already in the main chat”）。现在可以拖到任何组件：
// 目标有会话就互换，没有会话（或空位上的新组件）就搬过去，主聊天变成新的草稿。
/// The main chat's session pinned into extra chat `id`, which had `before` pinned.
fn move_out(cells: &mut [Cell], id: &str, session: &str, before: &str) -> Drop {
    if before.is_empty() || before == session {
        pin(cells, id, session);
        Drop::Moved
    } else {
        Drop::Swap(before.to_owned())
    }
}

/// A session dropped at (col, row): onto a chat widget, or onto an empty spot (a new chat widget there).
/// Another widget under the pointer refuses the drop (widgets are never split).
pub(super) fn drop_at(
    cells: &mut Vec<Cell>,
    session: &str,
    active: Option<&str>,
    (col, row): (i32, i32),
) -> Drop {
    let target = at(cells, col, row).map(|c| (c.id, c.pin.clone()));
    let (target, before) = target.unzip();
    match target.map(number) {
        Some(1) => Drop::Main,
        Some(n) if n > 1 && active == Some(session) => move_out(
            cells,
            target.unwrap_or_default(),
            session,
            &before.unwrap_or_default(),
        ),
        Some(n) if n > 1 => {
            pin(cells, target.unwrap_or_default(), session);
            Drop::Pinned
        }
        _ => {
            // No main chat yet: the first chat placed is the main one.
            let main = cells.iter().all(|c| c.id != "chat");
            let id = if main { Some("chat") } else { free_slot(cells) };
            let Some(id) = id else {
                return Drop::Refused(NO_SLOT);
            };
            if !layout::add_at(cells, id, Some((col, row))) {
                return Drop::Refused(NO_ROOM);
            }
            if main {
                return Drop::Main;
            }
            pin(cells, id, session);
            if active == Some(session) {
                Drop::Moved
            } else {
                Drop::Pinned
            }
        }
    }
}

/// "Open in a new chat widget" (Ctrl+click / middle click on a session row).
pub(super) fn open_new(cells: &mut Vec<Cell>, session: &str, active: Option<&str>) -> Drop {
    if cells.iter().all(|c| c.id != "chat") {
        return if layout::add(cells, "chat") {
            Drop::Main
        } else {
            Drop::Refused(NO_ROOM)
        };
    }
    if cells.iter().any(|c| c.pin == session) {
        return Drop::Pinned;
    }
    let Some(id) = free_slot(cells) else {
        return Drop::Refused(NO_SLOT);
    };
    if !layout::add(cells, id) {
        return Drop::Refused(NO_ROOM);
    }
    pin(cells, id, session);
    if active == Some(session) {
        Drop::Moved
    } else {
        Drop::Pinned
    }
}

/// Top bar `1 | 2 | 3 | 4`: tiles `count` chats evenly across the grid (keeping the Sessions widget if
/// shown), preserving existing pins and filling new slots with the most recent sessions.
pub(super) fn set_chats(
    cells: &mut Vec<Cell>,
    count: i32,
    active: Option<&str>,
    recent: &[String],
) {
    let count = count.clamp(1, 4);
    let sessions = cells.iter().find(|c| c.id == "sessions").cloned();
    let left = sessions.as_ref().map_or(0, |s| s.w.clamp(1, 4));
    let avail = COLS - left;

    let mut pins: Vec<String> = cells
        .iter()
        .filter(|c| number(c.id) > 1 && !c.pin.is_empty() && active != Some(c.pin.as_str()))
        .map(|c| c.pin.clone())
        .collect();
    pins.dedup();
    for id in recent {
        if pins.len() + 1 >= usize::try_from(count).unwrap_or(1) {
            break;
        }
        if active != Some(id.as_str()) && !pins.contains(id) {
            pins.push(id.clone());
        }
    }

    let mut next = Vec::new();
    if let Some(mut s) = sessions {
        s.col = 0;
        s.row = 0;
        s.w = left;
        s.h = ROWS;
        next.push(s);
    }
    let slots: Vec<(i32, i32, i32, i32)> = match count {
        1 => vec![(left, 0, avail, ROWS)],
        2 => {
            let w1 = avail / 2;
            vec![(left, 0, w1, ROWS), (left + w1, 0, avail - w1, ROWS)]
        }
        3 => {
            let w1 = (avail + 2) / 3;
            let w2 = (avail + 1) / 3;
            let w3 = avail - w1 - w2;
            vec![
                (left, 0, w1, ROWS),
                (left + w1, 0, w2, ROWS),
                (left + w1 + w2, 0, w3, ROWS),
            ]
        }
        _ => {
            let w1 = avail / 2;
            let w2 = avail - w1;
            let h1 = ROWS / 2;
            let h2 = ROWS - h1;
            vec![
                (left, 0, w1, h1),
                (left + w1, 0, w2, h1),
                (left, h1, w1, h2),
                (left + w1, h1, w2, h2),
            ]
        }
    };
    let ids = ["chat", "chat2", "chat3", "chat4"];
    for (idx, (col, row, w, h)) in slots.into_iter().enumerate() {
        let pin = if idx == 0 {
            String::new()
        } else {
            pins.get(idx - 1).cloned().unwrap_or_default()
        };
        next.push(Cell {
            id: ids[idx],
            col,
            row,
            w,
            h,
            pin,
        });
    }
    *cells = next;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Vec<Cell> {
        layout::parse("sessions:0,0,2,12;chat:2,0,4,12;chat2:6,0,4,6@b")
    }

    #[test]
    fn drops_route_by_target() {
        let mut cells = grid();
        assert_eq!(drop_at(&mut cells, "c", Some("a"), (3, 3)), Drop::Main);
        assert_eq!(drop_at(&mut cells, "c", Some("a"), (7, 2)), Drop::Pinned);
        assert_eq!(cells[2].pin, "c");
        // The main chat's session on a chat showing "c": the two swap (the pin changes in `session_opened`).
        assert_eq!(
            drop_at(&mut cells, "a", Some("a"), (7, 2)),
            Drop::Swap("c".into())
        );
        assert_eq!(cells[2].pin, "c");
        // Empty spot: a new chat3 there, pinned.
        assert_eq!(drop_at(&mut cells, "d", Some("a"), (8, 9)), Drop::Pinned);
        assert!(cells.iter().any(|c| c.id == "chat3" && c.pin == "d"));
        // The main chat's session on an empty spot: it moves into a new chat (the main chat starts a draft).
        let mut fresh = grid();
        assert_eq!(drop_at(&mut fresh, "a", Some("a"), (8, 9)), Drop::Moved);
        assert!(fresh.iter().any(|c| c.id == "chat3" && c.pin == "a"));
        // On a non-chat widget: refused, nothing is split.
        assert_eq!(
            drop_at(&mut cells, "e", Some("a"), (0, 9)),
            Drop::Refused(NO_ROOM)
        );
        assert!(cells.iter().all(|c| c.id != "chat4"));
        // Moving "d" to chat2 unpins it from chat3.
        pin(&mut cells, "chat2", "d");
        assert_eq!(cells.iter().filter(|c| c.pin == "d").count(), 1);
    }

    #[test]
    fn opening_a_pinned_session_swaps_it_with_the_main_chat() {
        let mut cells = grid();
        assert!(swap_in(&mut cells, "b", Some("a")));
        assert_eq!(cells[2].pin, "a");
        assert!(!swap_in(&mut cells, "z", Some("a")));
        assert_eq!(open_new(&mut cells, "e", Some("b")), Drop::Pinned);
        assert!(cells.iter().any(|c| c.id == "chat3" && c.pin == "e"));
        assert_eq!(number("chat4"), 4);
        assert_eq!(free_slot(&cells), Some("chat4"));
        assert_eq!(number("chat12"), 12);
        assert_eq!(extra("chat12"), Some("chat12"));
        assert_eq!(
            (number("chat1"), number("chat07"), number("chatx")),
            (0, 0, 0)
        );
    }

    #[test]
    fn extra_chats_are_limited_only_by_room() {
        // A grid of 1×1 cells filled with chats: the 5th, 6th, … chat widget still gets added.
        let mut cells = layout::parse("chat:0,0,1,1");
        for n in 0..6 {
            let session = format!("s{n}");
            assert_eq!(open_new(&mut cells, &session, None), Drop::Pinned);
        }
        assert_eq!(cells.len(), 7);
        assert!(cells.iter().any(|c| c.id == "chat7" && c.pin == "s5"));
        assert_eq!(layout::parse(&layout::serialize(&cells)), cells);
    }

    #[test]
    fn set_chats_tiles_one_to_four_and_fills_recent_pins() {
        let mut cells = grid();
        let recent = vec!["a".into(), "b".into(), "c".into(), "d".into(), "e".into()];
        set_chats(&mut cells, 4, Some("a"), &recent);
        assert_eq!(cells.iter().filter(|c| number(c.id) > 0).count(), 4);
        assert!(cells.iter().any(|c| c.id == "sessions" && c.w == 2));
        assert!(cells.iter().any(|c| c.id == "chat2" && c.pin == "b"));
        assert!(cells.iter().any(|c| c.id == "chat3" && c.pin == "c"));
        assert!(cells.iter().any(|c| c.id == "chat4" && c.pin == "d"));
        assert_eq!(layout::parse(&layout::serialize(&cells)), cells);

        set_chats(&mut cells, 1, Some("a"), &recent);
        assert_eq!(cells.iter().filter(|c| number(c.id) > 0).count(), 1);
        assert!(cells
            .iter()
            .any(|c| c.id == "chat" && c.col == 2 && c.w == 10 && c.h == 12));
    }
}
