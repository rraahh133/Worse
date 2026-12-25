//! How long a run waits for a provider that says nothing.
//!
//! A connection can get stuck: no error, no byte, until the time for the task is over. Healthy ones are never silent
//! for a minute, but a provider that hides its thinking is. So the wait is short only once thinking was seen, and
//! every call given up doubles it.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

const MOST: Duration = Duration::from_secs(600);

pub struct Patience {
    /// For a provider that shows its thinking, and for one that has not done so yet.
    open: Duration,
    hidden: Duration,
    shown: AtomicBool,
    given_up: AtomicU32,
}

impl Default for Patience {
    fn default() -> Self {
        Self::new(Duration::from_secs(120), Duration::from_secs(300))
    }
}

impl Patience {
    pub const fn new(open: Duration, hidden: Duration) -> Self {
        Self {
            open,
            hidden,
            shown: AtomicBool::new(false),
            given_up: AtomicU32::new(0),
        }
    }

    /// How long the next byte may take. `thinking`: the answer has shown some.
    pub fn wait(&self, thinking: bool) -> Duration {
        let shown = self.shown.fetch_or(thinking, Ordering::Relaxed) || thinking;
        let wait = if shown { self.open } else { self.hidden };
        let doubled = 1 << self.given_up.load(Ordering::Relaxed).min(8);
        (wait * doubled).min(MOST)
    }

    /// A call was silent for longer than that.
    pub fn give_up(&self) {
        self.given_up.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_provider_gets_less_time_once_its_thinking_was_seen_and_more_after_each_try() {
        let patience = Patience::default();
        let secs = |thinking| patience.wait(thinking).as_secs();
        assert_eq!(secs(false), 300);
        assert_eq!(secs(true), 120);
        assert_eq!(secs(false), 120, "the next call of the same run");
        patience.give_up();
        assert_eq!(secs(false), 240);
        patience.give_up();
        assert_eq!(secs(false), 480);
        for _ in 0..40 {
            patience.give_up();
        }
        assert_eq!(secs(false), 600);
    }
}
