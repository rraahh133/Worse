//! Which commands the web AI apps may run directly, which wait for approval in Harness, which never run.
//!
//! A command line is split into simple commands ([`words`]); each one runs on its own only when its program is on
//! the list of harmless ones ([`programs`]) and every path it names is inside the project and not a secret
//! ([`paths`]). What is not known or not clear waits for the user.
//!
//! Still a safety net, not a sandbox: `cargo test` or `node x.js` run whatever the project's files say, and in
//! `acceptEdits` mode the web app can edit those files. Ask mode is the strict choice.

use std::path::Path;

mod builders;
mod git;
mod names;
mod paths;
mod programs;
mod tables;
mod words;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod trick_tests;

/// Verdict for one `run_command`, weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Run,
    /// Needs the user's approval in Harness; the reason is shown there.
    Confirm(&'static str),
    /// Dangerous to the computer (sudo, wiping, force push, shutdown): never runs, except when the chat open
    /// in Harness is in Machine mode, where the user allowed everything.
    Dangerous(&'static str),
    /// Reads secrets that would leave the computer through the web app: never runs.
    Blocked(&'static str),
}

impl Verdict {
    fn rank(self) -> u8 {
        match self {
            Self::Run => 0,
            Self::Confirm(_) => 1,
            Self::Dangerous(_) => 2,
            Self::Blocked(_) => 3,
        }
    }

    /// The stricter of two verdicts; the first one's reason stays when they are equal.
    fn max(self, other: Self) -> Self {
        if other.rank() > self.rank() {
            other
        } else {
            self
        }
    }
}

/// Classifies a command run in `root` by the shell of this computer (PowerShell on Windows, else `sh`).
pub(crate) fn classify(root: &Path, command: &str) -> Verdict {
    judge(root, command, cfg!(windows))
}

/// Verdict on a text that is not a command but could make an agent open a secret (a prompt for `start_agent`).
pub(crate) fn names_login(text: &str) -> bool {
    text.split_whitespace()
        .any(|word| matches!(names::word(word), Verdict::Blocked(_)))
}

fn judge(root: &Path, command: &str, windows: bool) -> Verdict {
    let parsed = words::parse(command, windows);
    let mut place = paths::Place::new(root, windows, parsed.grouped);
    let mut worst = Verdict::Run;
    // 管道里更早的命令列出过文件：`gci -r | sort | gc` 会读出每一个。
    let mut listed = false;
    for mut segment in parsed.segments {
        listed &= segment.joined;
        worst = worst.max(programs::strip(&mut segment));
        let program = programs::name(&segment);
        worst = worst.max(programs::judge(&program, &segment, listed, windows));
        worst = worst.max(place.check(&program, &segment));
        listed |= programs::lists_files(&program);
    }
    worst.max(parsed.unclear.map_or(Verdict::Run, Verdict::Confirm))
}
