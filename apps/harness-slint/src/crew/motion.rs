//! What a character can be seen doing. Clawd has a clip for each (`art/clawd.png`, one per row); the others show the
//! nearest of their six poses.

use super::art::Pose;

/// Pictures of a clip per second.
pub(super) const RATE: f32 = 8.0;

/// In the order of the rows in `art/clawd.png`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Motion {
    Rest,
    Walk,
    Startled,
    Think,
    Type,
    Shell,
    Build,
    Test,
    Search,
    Read,
    Team,
    Plan,
    Tool,
    Sweep,
    Ask,
    Wave,
    Dizzy,
    Done,
    Sleep,
    Coffee,
    Music,
    Dance,
    Yoga,
    Juggle,
    Lift,
}

/// Pictures in each clip.
const LENGTH: [u8; 25] = [
    32, 10, 19, 29, 19, 24, 32, 24, 29, 32, 29, 32, 29, 32, 32, 32, 13, 16, 24, 32, 24, 32, 32, 24,
    16,
];

/// What it does with free time.
pub(super) const HOBBIES: [Motion; 8] = [
    Motion::Sleep,
    Motion::Coffee,
    Motion::Music,
    Motion::Dance,
    Motion::Yoga,
    Motion::Juggle,
    Motion::Lift,
    Motion::Sleep,
];

impl Motion {
    pub fn length(self) -> u8 {
        LENGTH[self as usize]
    }

    /// By the title of the step a session is at ("Edit src/queue.rs", "cargo test -p hub").
    pub fn of_step(note: &str) -> Self {
        let note = note.to_lowercase();
        let first = note
            .split(|c: char| !c.is_ascii_alphanumeric())
            .find(|w| !w.is_empty())
            .unwrap_or_default();
        let has = |words: &[&str]| words.iter().any(|w| note.contains(w));
        match first {
            "" | "thinking" | "think" => Self::Think,
            "edit" | "write" | "multiedit" | "create" | "update" | "patch" | "apply" => Self::Type,
            "read" | "view" | "open" | "fetch" | "webfetch" => Self::Read,
            "grep" | "glob" | "search" | "find" | "websearch" | "list" | "rg" | "ls" => {
                Self::Search
            }
            "agent" | "task" | "delegate" | "subagent" => Self::Team,
            "todowrite" | "plan" | "todo" => Self::Plan,
            "delete" | "remove" | "rm" | "clean" => Self::Sweep,
            _ if has(&["test", "clippy", "lint", "check"]) => Self::Test,
            _ if has(&["build", "compile", "install", "deploy"]) => Self::Build,
            _ if has(&["mcp__", "screenshot", "click"]) => Self::Tool,
            _ => Self::Shell,
        }
    }

    /// For a character with six poses; `beat`: seconds since it began.
    pub(super) fn pose(self, beat: f32) -> Pose {
        let turn = |rate: f32| (beat * rate) % 2.0 < 1.0;
        match self {
            Self::Walk if turn(6.0) => Pose::Step,
            Self::Startled if turn(4.0) => Pose::Step,
            Self::Dance | Self::Juggle | Self::Lift if turn(2.0) => Pose::Step,
            Self::Startled
            | Self::Ask
            | Self::Wave
            | Self::Done
            | Self::Dance
            | Self::Juggle
            | Self::Lift => Pose::Call,
            Self::Dizzy => Pose::Fail,
            Self::Sleep => Pose::Sleep,
            Self::Walk | Self::Rest | Self::Coffee | Self::Music | Self::Yoga => Pose::Rest,
            _ if turn(2.0) => Pose::Work,
            _ => Pose::Step,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Motion;

    #[test]
    fn the_step_of_a_session_picks_what_is_shown() {
        for (note, motion) in [
            ("", Motion::Think),
            ("Edit src/queue.rs", Motion::Type),
            ("Read D:\\a\\test.rs", Motion::Read),
            ("grep -n main", Motion::Search),
            ("`cargo test -p hub`", Motion::Test),
            ("npm run build", Motion::Build),
            ("git status", Motion::Shell),
            ("Task: review the queue", Motion::Team),
        ] {
            assert_eq!(Motion::of_step(note), motion, "{note}");
        }
    }
}
