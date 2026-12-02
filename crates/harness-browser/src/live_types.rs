//! Messages between the Browser widget and the live feed (`live`).

/// What the widget sends.
#[derive(Debug, Clone)]
pub enum Input {
    /// `kind`: `down` / `up` / `move`; `x`, `y`: 0..1 of the picture; `button`: 0 left, 1 middle, 2 right.
    Mouse {
        kind: String,
        x: f64,
        y: f64,
        button: u8,
        clicks: u32,
    },
    /// Wheel at (`x`, `y`, 0..1) by (`dx`, `dy`) CSS px.
    Wheel {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    /// A key press as the UI toolkit reports it: the text (special keys use Slint's private-use characters).
    Key {
        text: String,
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
    },
    /// Text typed at once (a paste from the user's clipboard).
    Text(String),
    Navigate(String),
    /// `back` / `forward` / `reload`.
    History(String),
    NewTab,
}

/// What the widget shows.
#[derive(Debug, Clone)]
pub enum Update {
    /// One JPEG frame of the active tab.
    Frame(Vec<u8>),
    Location {
        title: String,
        url: String,
    },
    /// Empty when everything works.
    Status(String),
    /// The last thing an agent did (`seq` changes with every action).
    Caption {
        seq: String,
        text: String,
    },
}
