//! Tells the model now and then how long it has been working: it has no clock of its own. Without this, runs
//! end at the time limit of whoever started them with the work done and checked over and over, or with
//! everything studied and nothing written. Files the task names that are still not there are listed: that is
//! harder to pass over than the question whether all is in place. A first version of everything at once is only
//! asked for while nothing is written; a change across many files goes on where it is.

use std::time::{Duration, Instant};

/// The first note; each later one comes after twice the time.
const FIRST: Duration = Duration::from_secs(3 * 60);
/// While files are missing the next note comes after this time, later in the run after a quarter of the time so far.
const AGAIN: Duration = Duration::from_secs(2 * 60);

/// What the run has to show so far.
#[derive(Default)]
pub struct Work {
    /// The files of the task that are not there.
    pub missing: Vec<String>,
    /// Whether it has written any file yet.
    pub begun: bool,
}

pub struct Clock {
    started: Instant,
    /// When the note is due that comes whatever is there.
    next: Duration,
    /// When to look for missing files again.
    look: Duration,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            next: FIRST,
            look: FIRST,
        }
    }
}

impl Clock {
    /// The note that is due, if any. `work` looks what is there.
    pub fn note(&mut self, work: impl FnOnce() -> Work) -> Option<String> {
        self.at(self.started.elapsed(), work)
    }

    #[cfg(test)]
    pub fn look_now(&mut self) {
        self.look = Duration::ZERO;
    }

    fn at(&mut self, elapsed: Duration, work: impl FnOnce() -> Work) -> Option<String> {
        if elapsed < self.look {
            return None;
        }
        let Work { missing, begun } = work();
        let due = elapsed >= self.next;
        while self.next <= elapsed {
            self.next *= 2;
        }
        let minutes = elapsed.as_secs() / 60;
        if missing.is_empty() {
            self.look = self.next;
            let next = if begun {
                "write what is missing next"
            } else {
                "write a complete first version in your next call from what you know now"
            };
            return due.then(|| {
                format!(
                    "\n\n[Harness] {minutes} min since the start. Is every file or change the task asks for in place? \
                     If not, {next}, open questions or not, and correct it afterwards. If it is in place and checked, \
                     finish."
                )
            });
        }
        self.look = elapsed + AGAIN.max(elapsed / 4);
        Some(format!(
            "\n\n[Harness] {minutes} min since the start. These files are named in the task and do not exist yet: {}. \
             Write the ones you are asked to make in your next call: a complete first version from what you know \
             now, open questions or not. Correct it afterwards.",
            missing.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Clock, Duration, Work};

    /// The minutes from 0 to `end` that have a note, with a call every minute; `there` = when the file appears.
    fn notes(end: u64, there: u64) -> (Vec<u64>, Vec<u64>) {
        let mut clock = Clock::default();
        let (mut named, mut plain) = (Vec::new(), Vec::new());
        for minute in 0..=end {
            let work = || {
                let mut work = Work::default();
                if minute < there {
                    work.missing = vec!["/app/a.py".to_owned(), "b.csv".to_owned()];
                }
                work
            };
            let Some(note) = clock.at(Duration::from_secs(minute * 60), work) else {
                continue;
            };
            assert!(note.contains(&format!("] {minute} min ")), "{note}");
            if note.contains("do not exist yet: /app/a.py, b.csv. Write") {
                named.push(minute);
            } else {
                plain.push(minute);
            }
        }
        (named, plain)
    }

    #[test]
    fn notes_come_after_3_6_12_minutes_and_a_long_command_gives_one() {
        assert_eq!(notes(24, 0), (vec![], vec![3, 6, 12, 24]));
        let mut clock = Clock::default();
        let mut at = |minutes: u64| {
            clock
                .at(Duration::from_secs(minutes * 60), Work::default)
                .is_some()
        };
        assert!(!at(2) && at(4) && !at(5) && at(13) && !at(23) && at(24));
    }

    #[test]
    fn a_first_version_is_asked_for_until_something_is_written() {
        let note = |begun: bool| {
            let work = || Work {
                begun,
                ..Work::default()
            };
            let note = Clock::default().at(Duration::from_secs(200), work);
            note.unwrap_or_default()
        };
        assert!(note(false).contains("If not, write a complete first version in your next call"));
        assert!(note(true).contains("If not, write what is missing next, open questions or not"));
    }

    #[test]
    fn missing_files_are_named_until_they_are_there() {
        assert_eq!(notes(12, 8), (vec![3, 5, 7], vec![12]));
        assert_eq!(notes(30, 99).0, [3, 5, 7, 9, 12, 15, 19, 24, 30]);
    }
}
