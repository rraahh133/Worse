//! Tells the model now and then how long it has been working: it has no clock of its own. Without this, runs
//! end at the time limit of whoever started them with the work done and checked over and over, or with
//! everything studied and nothing written. Files the task names that are still not there are listed: that is
//! harder to pass over than the question whether all is in place. A first version of everything at once is only
//! asked for while nothing is written; a change across many files goes on where it is.
//!
//! Two things a plain note does not do are said outright. A note that was already given twice and changed nothing
//! names the files again and asks for them in that call and nothing else: runs were seen that answered every note
//! with "let me write it now" and then read one more thing instead, four times over. And once everything is there
//! but the result has not changed for a while, the note is about finishing: the time after the last change went
//! into corner cases nobody asked about.

use std::time::{Duration, Instant};

/// The first note; each later one comes after twice the time.
const FIRST: Duration = Duration::from_secs(3 * 60);
/// While files are missing the next note comes after this time, later in the run after a quarter of the time so far.
const AGAIN: Duration = Duration::from_secs(2 * 60);
/// Notes about the same missing files that changed nothing before the note asks for them and nothing else.
const PASSED_OVER: u32 = 2;
/// Nothing has changed in the result for this long: the note is about finishing. Checking a finished result took
/// up to 5 minutes in runs that passed, so this is about where a run stops adding to it and starts going around.
const IDLE: Duration = Duration::from_secs(4 * 60);

/// What the run has to show so far.
#[derive(Default)]
pub struct Work {
    /// The files of the task that are not there.
    pub missing: Vec<String>,
    /// Whether it has written any file yet.
    pub begun: bool,
    /// How long ago the result last changed, where that is known (a file the task names was written in this run).
    pub fresh: Option<Duration>,
}

pub struct Clock {
    started: Instant,
    /// When the note is due that comes whatever is there.
    next: Duration,
    /// When to look for missing files again.
    look: Duration,
    /// Notes given so far about files that are still missing.
    asked: u32,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            next: FIRST,
            look: FIRST,
            asked: 0,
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
        let Work {
            missing,
            begun,
            fresh,
        } = work();
        let due = elapsed >= self.next;
        while self.next <= elapsed {
            self.next *= 2;
        }
        let minutes = elapsed.as_secs() / 60;
        if !missing.is_empty() {
            self.look = elapsed + AGAIN.max(elapsed / 4);
            self.asked += 1;
            return Some(write_them(minutes, &missing, self.asked));
        }
        self.asked = 0;
        // Only a change this run made says something: a file of the task that is older than the run was there
        // before it and tells nothing about the result.
        let standing = fresh.filter(|since| *since < elapsed && begun);
        if let Some(since) = standing.filter(|since| *since >= IDLE) {
            self.look = elapsed + IDLE;
            return Some(finish(minutes, since.as_secs() / 60));
        }
        // The plain note keeps its places; the result is looked at again as soon as it could have stood still.
        let idle_at = standing.map_or(self.next, |since| elapsed + IDLE.saturating_sub(since));
        self.look = self.next.min(idle_at);
        due.then(|| in_place(minutes, begun))
    }
}

/// The note while everything the task names is there.
fn in_place(minutes: u64, begun: bool) -> String {
    let next = if begun {
        "write what is missing next"
    } else {
        "write a complete first version in your next call from what you know now"
    };
    format!(
        "\n\n[Harness] {minutes} min since the start. Is every file or change the task asks for in place? If not, \
         {next}, open questions or not, and correct it afterwards. If it is in place and checked, finish."
    )
}

/// The note once the result has stopped changing: what is left is to finish or to fix what failed.
fn finish(minutes: u64, since: u64) -> String {
    format!(
        "\n\n[Harness] {minutes} min since the start, and the result has not changed for {since} min: these calls \
         added nothing to it. If your last check of it passed, finish now with a short summary. If it failed, change \
         what is wrong and check that one thing again. Cases and inputs the task does not mention are not part of it."
    )
}

/// The note that names the files that are not there; one that was passed over twice asks for them and nothing else.
fn write_them(minutes: u64, missing: &[String], asked: u32) -> String {
    let files = missing.join(", ");
    if asked > PASSED_OVER {
        return format!(
            "\n\n[Harness] {minutes} min since the start. You have been asked {asked} times now and these files are \
             still not there: {files}. Write them in this call and do nothing else first: a complete first version \
             from what you know, with short thinking. Correct them afterwards."
        );
    }
    format!(
        "\n\n[Harness] {minutes} min since the start. These files are named in the task and do not exist yet: \
         {files}. Write the ones you are asked to make in your next call: a complete first version from what you \
         know now, open questions or not. Correct it afterwards."
    )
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
            if note.contains("/app/a.py, b.csv") {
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

    #[test]
    fn the_third_note_about_the_same_files_asks_for_them_and_nothing_else() {
        let mut clock = Clock::default();
        let note = |clock: &mut Clock, minutes: u64| {
            let work = || Work {
                missing: vec!["vm.js".to_owned()],
                begun: false,
                fresh: None,
            };
            clock
                .at(Duration::from_secs(minutes * 60), work)
                .unwrap_or_default()
        };
        assert!(note(&mut clock, 3).contains("do not exist yet: vm.js"));
        assert!(note(&mut clock, 5).contains("do not exist yet: vm.js"));
        let firm = note(&mut clock, 7);
        assert!(
            firm.contains("asked 3 times now and these files are still not there: vm.js")
                && firm.contains("in this call and do nothing else first"),
            "{firm}"
        );
        // Once the file is there the count starts over: the next one that goes missing is asked for plainly.
        clock.at(Duration::from_secs(10 * 60), Work::default);
        assert!(note(&mut clock, 12).contains("do not exist yet: vm.js"));
    }

    #[test]
    fn a_result_that_stopped_changing_is_a_note_about_finishing() {
        let note = |minutes: u64, change: Option<u64>, begun: bool| {
            let work = || Work {
                begun,
                fresh: change.map(|m| Duration::from_secs(m * 60)),
                ..Work::default()
            };
            Clock::default()
                .at(Duration::from_secs(minutes * 60), work)
                .unwrap_or_default()
        };
        let done = note(12, Some(8), true);
        assert!(
            done.contains("12 min since the start, and the result has not changed for 8 min")
                && done.contains("finish now with a short summary"),
            "{done}"
        );
        // A result that stands still is seen between the plain notes, and said again after a while.
        let mut clock = Clock::default();
        let mut notes = Vec::new();
        for minute in 3..=18 {
            let work = || Work {
                begun: true,
                fresh: Some(Duration::from_secs((minute - 2) * 60)),
                ..Work::default()
            };
            if let Some(note) = clock.at(Duration::from_secs(minute * 60), work) {
                notes.push((minute, note.contains("has not changed for")));
            }
        }
        assert_eq!(
            notes,
            [(3, false), (6, true), (10, true), (14, true), (18, true)]
        );
        // Nothing written, a change just now, or a file older than the run: the plain note.
        for work in [
            (12, Some(8), false),
            (12, Some(2), true),
            (12, Some(20), true),
        ] {
            let plain = note(work.0, work.1, work.2);
            assert!(
                plain.contains("Is every file or change the task asks for"),
                "{plain}"
            );
        }
    }
}
