//! The chat each web app works in. The apps follow the chat open in Harness, but only from one user message to
//! the next: a user who opens another chat while the web model is still working must not have its next edit land
//! in the other project. `get_context` and `harness_say(kind=prompt)` move the app to the open chat.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::{ChatFocus, Gemini};

/// Without a call for this long the app counts as done and its next call starts in the open chat.
const IDLE: Duration = Duration::from_secs(30 * 60);
/// Conversations remembered at once.
const MAX: usize = 64;

/// Where one web conversation works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub root: PathBuf,
    /// `None`: the folder chosen on the card, no chat is open.
    pub chat: Option<ChatFocus>,
}

impl Place {
    pub(crate) fn session(&self) -> Option<&str> {
        self.chat.as_ref().map(|c| c.session.as_str())
    }
}

pub(crate) struct Bound {
    place: Place,
    used: Instant,
}

pub(crate) type Bindings = HashMap<String, Bound>;

impl Gemini {
    /// What is open in Harness now.
    pub(crate) fn open_place(&self) -> Option<Place> {
        let chat = self.focus();
        let root = self.project()?;
        Some(Place { root, chat })
    }

    /// Where `caller` works. `follow` moves it to the chat open in Harness; the flag tells whether that changed
    /// the folder or chat it worked in before.
    pub(crate) fn place(&self, caller: &str, follow: bool) -> Option<(Place, bool)> {
        let mut bindings = super::lock(&self.bindings);
        bindings.retain(|_, b| b.used.elapsed() < IDLE && b.place.root.is_dir());
        let before = bindings.get(caller).map(|b| b.place.clone());
        let place = match &before {
            Some(place) if !follow => place.clone(),
            _ => self.open_place()?,
        };
        if bindings.len() >= MAX && before.is_none() {
            let oldest = bindings.iter().min_by_key(|(_, b)| b.used);
            if let Some(key) = oldest.map(|(key, _)| key.clone()) {
                bindings.remove(&key);
            }
        }
        let moved = before.is_some_and(|b| b.root != place.root || b.session() != place.session());
        bindings.insert(
            caller.to_owned(),
            Bound {
                place: place.clone(),
                used: Instant::now(),
            },
        );
        Some((place, moved))
    }

    /// A line for the web model when the user has another project open than the one it works in.
    pub(crate) fn elsewhere(&self, place: &Place) -> Option<String> {
        let open = self.open_place()?;
        (open.root != place.root).then(|| {
            format!(
                "\n\n[Harness: the user opened another project ({}). This call still worked in {}. Call \
                 get_context to move there, only if the user asks for it.]",
                open.root.display(),
                place.root.display()
            )
        })
    }

    /// Forgets every binding (the apps were disconnected or set up again).
    pub(crate) fn unbind(&self) {
        super::lock(&self.bindings).clear();
    }
}
