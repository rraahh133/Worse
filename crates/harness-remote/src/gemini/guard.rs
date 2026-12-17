//! Which commands the web AI apps may run directly, which wait for approval in Harness, which never run.
//!
//! A safety net, not a sandbox: scripts and interpreters (`node x.js`, `python -c`) cannot be inspected.

/// Verdict for one `run_command`.
#[derive(Debug, Clone, PartialEq, Eq)]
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

const DANGEROUS: &[(&str, &str)] = &[
    ("sudo ", "sudo is never run"),
    ("doas ", "doas is never run"),
    ("rm -rf ~", "deleting the home folder is never run"),
    ("rm -rf /", "deleting from the root is never run"),
    ("rm -rf $home", "deleting the home folder is never run"),
    ("--no-preserve-root", "deleting from the root is never run"),
    ("git push --force", "force pushes are never run"),
    ("git push -f", "force pushes are never run"),
    ("--force-with-lease", "force pushes are never run"),
    ("mkfs", "formatting disks is never run"),
    ("format-volume", "formatting disks is never run"),
    ("format c:", "formatting disks is never run"),
    ("diskpart", "disk tools are never run"),
    ("shutdown", "shutting the computer down is never run"),
    ("reboot", "restarting the computer is never run"),
    ("restart-computer", "restarting the computer is never run"),
    ("stop-computer", "shutting the computer down is never run"),
];

const BLOCKED: &[(&str, &str)] = &[
    (".ssh", "SSH keys are off limits"),
    (".harness", "Harness's own data is off limits"),
    ("providers.json", "Harness's API keys are off limits"),
    ("remote.json", "Harness's device tokens are off limits"),
    ("accounts.json", "Harness's accounts are off limits"),
    ("gemini-web.json", "Harness's Gemini tokens are off limits"),
    (".credentials.json", "agent logins are off limits"),
    ("auth.json", "agent logins are off limits"),
];

const CONFIRM: &[(&str, &str)] = &[
    ("git push", "pushes to a remote"),
    ("git reset --hard", "throws away uncommitted work"),
    ("git clean", "deletes untracked files"),
    ("git checkout -- ", "throws away uncommitted work"),
    ("git restore", "can throw away uncommitted work"),
    ("git branch -d", "deletes a branch"),
    ("git branch -D", "deletes a branch"),
    ("git tag", "changes tags"),
    ("git rebase", "rewrites history"),
    ("curl ", "talks to the internet"),
    ("wget ", "talks to the internet"),
    ("invoke-webrequest", "talks to the internet"),
    ("invoke-restmethod", "talks to the internet"),
    ("iwr ", "talks to the internet"),
    ("irm ", "talks to the internet"),
    ("ssh ", "connects to another machine"),
    ("scp ", "copies to another machine"),
    ("npm publish", "publishes a package"),
    ("cargo publish", "publishes a crate"),
    ("npm install -g", "installs software globally"),
    ("npm i -g", "installs software globally"),
    ("pip install", "installs software"),
    ("winget ", "installs software"),
    ("choco ", "installs software"),
    ("scoop ", "installs software"),
    ("apt ", "installs software"),
    ("apt-get ", "installs software"),
    ("pacman ", "installs software"),
    ("brew ", "installs software"),
    ("rm -r", "deletes folders"),
    ("rm -fr", "deletes folders"),
    ("remove-item", "deletes files"),
    ("rmdir", "deletes folders"),
    ("del ", "deletes files"),
    ("kill ", "stops processes"),
    ("stop-process", "stops processes"),
    ("taskkill", "stops processes"),
    ("set-executionpolicy", "changes the system"),
    ("reg ", "changes the registry"),
    ("setx ", "changes the system"),
    ("chmod ", "changes permissions"),
    ("chown ", "changes owners"),
    ("docker ", "runs containers"),
    ("gh ", "acts on GitHub"),
];

/// Classifies a command; `outside` tells whether it names an absolute path outside the project.
pub(crate) fn classify(command: &str, outside: bool) -> Verdict {
    let text = format!(" {} ", command.to_lowercase().replace('\\', "/"));
    for (needle, reason) in BLOCKED {
        if text.contains(&needle.to_lowercase()) {
            return Verdict::Blocked(reason);
        }
    }
    for (needle, reason) in DANGEROUS {
        if text.contains(&needle.to_lowercase()) {
            return Verdict::Dangerous(reason);
        }
    }
    for (needle, reason) in CONFIRM {
        if text.contains(&format!(" {}", needle.to_lowercase()))
            || text.contains(&format!(";{}", needle.to_lowercase()))
            || text.contains(&format!("|{}", needle.to_lowercase()))
            || text.contains(&format!("&{}", needle.to_lowercase()))
        {
            return Verdict::Confirm(reason);
        }
    }
    if outside {
        return Verdict::Confirm("works outside the project folder");
    }
    Verdict::Run
}

#[cfg(test)]
mod tests {
    use super::{classify, Verdict};

    #[test]
    fn verdicts() {
        assert_eq!(classify("cargo test -p x", false), Verdict::Run);
        assert_eq!(classify("git status && git diff", false), Verdict::Run);
        assert!(matches!(
            classify("git push origin main", false),
            Verdict::Confirm(_)
        ));
        assert!(matches!(
            classify("cd x; curl https://a", false),
            Verdict::Confirm(_)
        ));
        assert!(matches!(
            classify("sudo rm x", false),
            Verdict::Dangerous(_)
        ));
        assert!(matches!(
            classify("cat ~/.ssh/id_ed25519", false),
            Verdict::Blocked(_)
        ));
        assert!(matches!(
            classify("git push --force", false),
            Verdict::Dangerous(_)
        ));
        assert!(matches!(classify("ls", true), Verdict::Confirm(_)));
        // 不要把 "address" 误判成 "del "。
        assert_eq!(classify("echo address", false), Verdict::Run);
    }
}
