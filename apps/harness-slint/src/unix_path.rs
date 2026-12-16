//! PATH repair for apps started from a desktop launcher (macOS Finder/Dock, Linux .desktop/uwsm/walker).
//!
//! Such a process gets the session PATH, without the directories the user's login shell adds (`~/.local/bin`,
//! mise/asdf shims, nvm, npm-global, Homebrew). Agent CLIs and ACP adapters live there, so Harness asks the
//! login shell for its PATH once at startup and appends the well-known directories.

use std::path::PathBuf;

/// The login shell's `$PATH` (`$SHELL -l -i -c`), or `None` after 5 s or on error.
pub(crate) fn login_shell_path() -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    const MARK: &str = "__HARNESS_PATH__";
    let fallback = if cfg!(target_os = "macos") {
        "/bin/zsh"
    } else {
        "/bin/bash"
    };
    let shell = std::env::var_os("SHELL")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.into());
    let mut child = Command::new(shell)
        .args([
            "-l",
            "-i",
            "-c",
            &format!("printf '{MARK}%s{MARK}' \"$PATH\""),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    out.split(MARK).nth(1).map(str::to_owned)
}

/// Well-known per-user and system tool directories that a launcher PATH often lacks.
pub(crate) fn well_known_dirs(home: Option<&std::path::Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if cfg!(target_os = "macos") {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
    }
    dirs.push(PathBuf::from("/usr/local/bin"));
    if let Some(home) = home {
        for rel in [
            ".local/bin",
            ".local/share/mise/shims",
            ".asdf/shims",
            ".npm-global/bin",
            ".bun/bin",
            ".volta/bin",
            ".cargo/bin",
        ] {
            dirs.push(home.join(rel));
        }
    }
    dirs
}

/// `current` followed by every `extra` dir not already present (order kept, duplicates and empties dropped).
pub(crate) fn merge(current: Vec<PathBuf>, extra: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut dirs = current;
    for dir in extra {
        if !dir.as_os_str().is_empty() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// Appends the login shell's PATH and the well-known dirs to this process's PATH.
// 修复：Linux 从启动器打开时没有登录 shell 的 PATH（Omarchy 的 Node 由 mise 安装），找不到 claude / claude-agent-acp。
pub(crate) fn fix_path() {
    let current: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let mut extra: Vec<PathBuf> = login_shell_path()
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from);
    extra.extend(well_known_dirs(home.as_deref()));
    if let Ok(joined) = std::env::join_paths(merge(current, extra)) {
        std::env::set_var("PATH", joined);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_keeps_order_and_drops_duplicates() {
        let a = PathBuf::from("/a");
        let b = PathBuf::from("/b");
        let c = PathBuf::from("/c");
        let merged = merge(
            vec![a.clone(), b.clone()],
            vec![b.clone(), PathBuf::new(), c.clone(), a.clone()],
        );
        assert_eq!(merged, vec![a, b, c]);
    }

    #[test]
    fn well_known_dirs_include_mise_and_local_bin() {
        let home = PathBuf::from("/home/u");
        let dirs = well_known_dirs(Some(&home));
        assert!(dirs.contains(&home.join(".local/bin")));
        assert!(dirs.contains(&home.join(".local/share/mise/shims")));
    }
}
