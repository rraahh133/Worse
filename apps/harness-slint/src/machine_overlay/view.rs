//! Text formatting for the computer-use overlay.

/// What the pill shows.
pub(super) struct View<'a> {
    pub(super) agent: &'a str,
    pub(super) agent_name: &'a str,
    pub(super) action: &'a str,
    pub(super) busy: bool,
}

pub(super) fn describe(kind: &str, text: &str) -> String {
    let verb = match kind {
        "click" => "Click",
        "double" => "Double-click",
        "right" => "Right-click",
        "move" => "Move",
        "drag" => "Drag",
        "drop" => "Drop",
        "scroll" => "Scroll",
        "type" => "Type",
        "key" => "Press",
        "screenshot" => "Look at the screen",
        "windows" => "List the windows",
        "open" => "Open",
        "elements" => "Read the controls",
        other => other,
    };
    let text = text.trim();
    if text.is_empty() {
        verb.to_owned()
    } else {
        let short: String = text.chars().take(70).collect();
        format!("{verb} {short}")
    }
}
