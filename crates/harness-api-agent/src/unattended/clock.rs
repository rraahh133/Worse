//! Tells the model now and then how long it has been working: it has no clock of its own. Without this, runs
//! end at the time limit of whoever started them with the work done and checked over and over, or with
//! everything studied and nothing written.

use std::time::{Duration, Instant};

/// The first note; each later one comes after twice the time.
const FIRST: Duration = Duration::from_secs(3 * 60);

pub struct Clock {
    started: Instant,
    next: Duration,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            next: FIRST,
        }
    }
}

impl Clock {
    /// The note that is due, if any.
    pub fn note(&mut self) -> Option<String> {
        self.at(self.started.elapsed())
    }

    fn at(&mut self, elapsed: Duration) -> Option<String> {
        if elapsed < self.next {
            return None;
        }
        while self.next <= elapsed {
            self.next *= 2;
        }
        Some(format!(
            "\n\n[Harness] {} min since the start. Is every file or change the task asks for in place? If not, write a \
             complete first version in your next call from what you know now, open questions or not, and correct \
             it afterwards. If it is in place and checked, finish.",
            elapsed.as_secs() / 60
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Clock, Duration};

    #[test]
    fn notes_come_after_3_6_12_minutes_and_a_long_command_gives_one() {
        let mut clock = Clock::default();
        let mut at = |minutes: u64| {
            clock
                .at(Duration::from_secs(minutes * 60))
                .map(|note| note.contains(&format!(" {minutes} min ")))
        };
        assert_eq!(at(2), None);
        assert_eq!(at(4), Some(true));
        assert_eq!(at(5), None);
        assert_eq!(at(13), Some(true));
        assert_eq!(at(23), None);
        assert_eq!(at(24), Some(true));
    }
}
