//! Tells the model now and then how long it has been working: it has no clock of its own, and a run that is
//! done but goes on checking is stopped by the time limit of whoever started it.

use std::time::{Duration, Instant};

/// The first note; each later one comes after twice the time.
const FIRST: Duration = Duration::from_secs(5 * 60);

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
            "\n\n[Harness] {} min since the start. If the result already meets the task, finish now. If not, get a \
             complete result in place before improving anything.",
            elapsed.as_secs() / 60
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Clock, Duration};

    #[test]
    fn notes_come_after_5_10_20_minutes_and_a_long_command_gives_one() {
        let mut clock = Clock::default();
        let mut at = |minutes: u64| {
            clock
                .at(Duration::from_secs(minutes * 60))
                .map(|note| note.contains(&format!(" {minutes} min ")))
        };
        assert_eq!(at(4), None);
        assert_eq!(at(6), Some(true));
        assert_eq!(at(9), None);
        assert_eq!(at(25), Some(true));
        assert_eq!(at(39), None);
        assert_eq!(at(40), Some(true));
    }
}
