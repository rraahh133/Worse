//! What the Live view follows besides the open session: its subagents and the other sessions, each behind its own
//! switch of the toolbar.

use super::{touch_as, AppWindow, ComponentHandle, LiveUi, Path, ToolContent, ToolLocation};

fn named<'a>(who: &'a str, fallback: &'a str) -> &'a str {
    let who = who.trim();
    if who.is_empty() {
        fallback
    } else {
        who
    }
}

/// A subagent under the open session read or edited a file: moves the view there only while the Live tab
/// follows subagents too.
pub(crate) fn touch_subagent(
    window: &AppWindow,
    who: &str,
    kind: Option<&str>,
    content: &[ToolContent],
    locations: &[ToolLocation],
) {
    if window.global::<LiveUi>().get_follow_subagents() {
        let who = named(who, "Subagent");
        touch_as(window, who, None, kind, content, locations);
    }
}

/// Another session edited a file: `(title, workspace, by one of its subagents)`. Its subagents count only while
/// the view follows subagents too.
pub(crate) fn touch_session(
    window: &AppWindow,
    (title, workspace, subagent): (&str, &Path, bool),
    kind: Option<&str>,
    content: &[ToolContent],
    locations: &[ToolLocation],
) {
    let live = window.global::<LiveUi>();
    if live.get_follow_sessions() && (!subagent || live.get_follow_subagents()) {
        let who = named(title, "Another session");
        touch_as(window, who, Some(workspace), kind, content, locations);
    }
}
