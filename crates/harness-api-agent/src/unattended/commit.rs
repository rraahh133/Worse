//! A last look at the repository when the model says it is done. A task that asks for a commit is not done while
//! changes are in none, and after a long run the model forgets the ones it made last.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

/// `git status` of a very large repository may take longer; then there is no last look.
const WAIT: Duration = Duration::from_secs(20);
/// Changes listed in the note.
const SHOWN: usize = 20;

/// What was in no commit when the run started, for a task that asks for one.
pub struct Commit {
    before: Vec<String>,
}

impl Commit {
    /// `None` when `task` does not ask for a commit.
    pub async fn asked(task: &str, cwd: &Path) -> Option<Self> {
        if !asks(task) {
            return None;
        }
        // Without a repository so far, all of a new one counts.
        let before = changes(cwd).await.unwrap_or_default();
        Some(Self { before })
    }

    /// The note for a run that ends with changes in no commit.
    pub async fn missing(&self, cwd: &Path) -> Option<String> {
        let mut new = changes(cwd).await?;
        new.retain(|change| !self.before.contains(change));
        if new.is_empty() {
            return None;
        }
        let more = new.len().saturating_sub(SHOWN);
        new.truncate(SHOWN);
        if more > 0 {
            new.push(format!("... and {more} more"));
        }
        Some(format!(
            "[Harness] The task asks for a commit, and these changes are in none (git status):\n{}\n\
             Commit what belongs to the task and delete your scratch files, then finish.",
            new.join("\n")
        ))
    }
}

/// Whether `task` asks for a commit: "commit everything", but not "the commit that broke it", "commit messages" or
/// "do not commit".
fn asks(task: &str) -> bool {
    const AFTER: &str = "after all and any as at each every everything in it on once only the them these this to when \
                         with your";
    const NOUN: &str =
        "a an any bad base each every first git's head initial last latest merge new next no one \
                        original per previous same single that the this which";
    const NOT: &str = "avoid cannot don never not without";
    let one_of = |list: &str, word: &str| list.split(' ').any(|known| known == word);
    let task = task.to_lowercase();
    let words: Vec<&str> = task
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.iter().enumerate().any(|(at, word)| {
        let before = &words[at.saturating_sub(3)..at];
        *word == "commit"
            && words.get(at + 1).map_or(true, |next| one_of(AFTER, next))
            && !before.last().is_some_and(|last| one_of(NOUN, last))
            && !before.iter().any(|word| one_of(NOT, word))
    })
}

/// The changes in no commit, one line each; `None` when `cwd` is in no repository.
async fn changes(cwd: &Path) -> Option<Vec<String>> {
    let mut git = super::shell::process("git --no-optional-locks status --porcelain");
    git.current_dir(cwd).stdin(Stdio::null()).kill_on_drop(true);
    let output = tokio::time::timeout(WAIT, git.output()).await.ok()?.ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    output
        .status
        .success()
        .then(|| text.lines().map(str::to_owned).collect())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use tokio_util::sync::CancellationToken;

    use super::*;

    #[test]
    fn only_a_task_that_wants_a_commit_asks_for_one() {
        for task in [
            "Please work on this in a new branch from main and commit everything when you are done.",
            "Fix the bug.\nCommit your changes with a short message.",
            "Add a test, then commit.",
            "You must commit the fix to the branch `fix-1`.",
            "git commit all of it",
        ] {
            assert!(asks(task), "{task}");
        }
        for task in [
            "A secret was accidentally committed; irrelevant files and commit messages remain untouched.",
            "Find the commit that broke the build.",
            "Do not commit the file.",
            "Don't commit anything; never commit to main.",
            "Write the hash of the last commit to /app/hash.txt.",
            "Committed work stays. Every commit in the log counts.",
        ] {
            assert!(!asks(task), "{task}");
        }
    }

    #[tokio::test]
    async fn changes_of_the_run_that_are_in_no_commit_are_named() {
        const TASK: &str = "Write b.txt and commit everything.";
        let dir = std::env::temp_dir().join(format!("harness-commit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old.txt"), "there before").unwrap();
        let git = |command: &'static str| {
            let dir = dir.clone();
            async move {
                let token = CancellationToken::new();
                crate::unattended::run_command(&dir, &token, command, None)
                    .await
                    .unwrap();
            }
        };
        assert!(Commit::asked("Write b.txt.", &dir).await.is_none());
        git("git init -q .").await;
        let commit = Commit::asked(TASK, &dir).await.unwrap();
        assert_eq!(commit.missing(&dir).await, None);
        std::fs::write(dir.join("b.txt"), "new").unwrap();
        let note = commit.missing(&dir).await.unwrap();
        assert!(note.contains("(git status):\n?? b.txt\nCommit"), "{note}");
        git("git add b.txt; git -c commit.gpgsign=false commit -q -m b").await;
        assert_eq!(commit.missing(&dir).await, None);
        for n in 0..=SHOWN {
            std::fs::write(dir.join(format!("scratch-{n}.txt")), "").unwrap();
        }
        let note = commit.missing(&dir).await.unwrap();
        assert!(note.contains("\n... and 1 more\nCommit"), "{note}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
