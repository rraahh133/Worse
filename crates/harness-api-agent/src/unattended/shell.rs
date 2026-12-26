//! `run_command` of a headless run. Unlike the interactive one it writes the output to a file: a server started
//! with `&` keeps running after the call because its output still has somewhere to go.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use super::output::{shorten, tidy, SHOWN_CHARS, WHOLE_CHARS};
use crate::process_tree::Tree;

pub const DEFAULT_SECS: u64 = 300;
const MAX_SECS: u64 = 24 * 60 * 60;
/// A command that writes more than this is stopped before it fills the disk.
const FILE_MAX: u64 = 2 * 1024 * 1024 * 1024;
/// Read of each end of a file too large to read whole.
const END_BYTES: u64 = 256 * 1024;
/// Commands at least this long tell how long they took.
const SLOW: Duration = Duration::from_secs(30);

enum End {
    Exit(ExitStatus),
    Timeout,
    TooMuch,
    Cancelled,
}

/// The shell of this machine: bash where there is one, because models write bash.
pub fn name() -> &'static str {
    if cfg!(windows) {
        "PowerShell"
    } else if Path::new("/bin/bash").exists() || Path::new("/usr/bin/bash").exists() {
        "bash"
    } else {
        "sh"
    }
}

/// `command` in the shell, with what it may see of our environment.
pub(super) fn process(command: &str) -> tokio::process::Command {
    let mut process = if name() == "bash" {
        let mut process = tokio::process::Command::new("bash");
        process.args(["-c", command]);
        process
    } else {
        crate::tools::shell(command)
    };
    environment(&mut process, std::env::vars_os());
    process
}

/// What a command sees that this process, with `vars`, does not, and the other way round.
fn environment(
    process: &mut tokio::process::Command,
    vars: impl Iterator<Item = (OsString, OsString)>,
) {
    // Nobody is there to leave a pager or to answer an installer.
    process
        .env("PAGER", "cat")
        .env("GIT_PAGER", "cat")
        .env("DEBIAN_FRONTEND", "noninteractive")
        // 修复：容器里没有配置 git 身份，commit 直接报错，任务要求提交的改动就等于没做。只有在没有
        // user.email 时 git 才会用 EMAIL，用户自己的身份不会被覆盖。
        .env("EMAIL", "worse-harness@localhost");
    for (name, value) in vars {
        let known = name.to_string_lossy();
        if known.starts_with("HARNESS_PROVIDER_") {
            // How the agent reaches its model, key included, is not for the commands it runs.
            process.env_remove(&name);
        } else if known == "EMAIL" {
            process.env(&name, value);
        }
    }
}

fn output_file() -> std::io::Result<(PathBuf, std::fs::File)> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let dir = std::env::temp_dir().join("harness-run");
    std::fs::create_dir_all(&dir)?;
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("{}-{number}.log", std::process::id()));
    let file = std::fs::File::create(&path)?;
    Ok((path, file))
}

/// Runs `command` in `cwd`; `Err` when it did not end with exit code 0.
pub async fn run(
    cwd: &Path,
    token: &CancellationToken,
    command: &str,
    secs: Option<u64>,
) -> Result<String, String> {
    let secs = secs.unwrap_or(DEFAULT_SECS).clamp(1, MAX_SECS);
    let (path, file) = output_file().map_err(|e| format!("no file for the output: {e}"))?;
    let errors = file.try_clone().map_err(|e| e.to_string())?;
    let mut process = process(command);
    process
        .current_dir(cwd)
        .stdout(Stdio::from(file))
        .stderr(Stdio::from(errors));
    let started = Instant::now();
    let mut tree = Tree::spawn(&mut process).map_err(|e| format!("cannot start the shell: {e}"))?;
    let end = tokio::select! {
        () = token.cancelled() => End::Cancelled,
        () = tokio::time::sleep(Duration::from_secs(secs)) => End::Timeout,
        () = grows_past(&path, FILE_MAX) => End::TooMuch,
        status = tree.wait() => match status {
            Ok(status) => End::Exit(status),
            Err(e) => return Err(e.to_string()),
        },
    };
    match end {
        End::Exit(_) => {}
        End::Cancelled => tree.kill().await,
        End::Timeout | End::TooMuch => tree.stop_foreground().await,
    }
    let (shown, kept) = printed(&path);
    if !kept {
        let _ = std::fs::remove_file(&path);
    }
    report(&end, shown, secs, started.elapsed())
}

/// Ends once the file at `path` is larger than `max`.
async fn grows_past(path: &Path, max: u64) {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if std::fs::metadata(path).is_ok_and(|meta| meta.len() > max) {
            return;
        }
    }
}

fn report(end: &End, mut text: String, secs: u64, took: Duration) -> Result<String, String> {
    if text.trim().is_empty() {
        "(no output)".clone_into(&mut text);
    } else {
        text.truncate(text.trim_end().len());
    }
    let note = match end {
        End::Exit(status) if status.success() => String::new(),
        End::Exit(status) => status
            .code()
            .map_or_else(|| "[killed]".to_owned(), |code| format!("[exit code {code}]")),
        End::Timeout => format!(
            "[stopped after {secs} s, its time limit; jobs it put in the background are still running. If it needs \
             longer, pass a larger timeout_secs, or run it in the background with its output in a file.]"
        ),
        End::TooMuch => "[stopped: it wrote more than 2 GB of output]".to_owned(),
        End::Cancelled => "[cancelled]".to_owned(),
    };
    if !note.is_empty() {
        let _ = write!(text, "\n{note}");
    }
    if took >= SLOW && !matches!(end, End::Timeout) {
        let _ = write!(text, "\n[took {} s]", took.as_secs());
    }
    if matches!(end, End::Exit(status) if status.success()) {
        Ok(text)
    } else {
        Err(text)
    }
}

/// What the command wrote so far, and whether the file is worth keeping because not all of it is shown.
fn printed(path: &Path) -> (String, bool) {
    let Ok((text, whole)) = read(path) else {
        return (String::new(), false);
    };
    let text = tidy(&text);
    if whole && text.len() <= WHOLE_CHARS {
        return (text, false);
    }
    let shown = shorten(&text, SHOWN_CHARS, &path.to_string_lossy(), whole);
    (shown, true)
}

/// The file as text; only both ends of a very large one (`false`).
fn read(path: &Path) -> std::io::Result<(String, bool)> {
    let mut file = std::fs::File::open(path)?;
    // Background jobs may go on writing: only what is there now counts.
    let len = file.metadata()?.len();
    let mut bytes = Vec::new();
    let whole = len <= 2 * END_BYTES;
    if whole {
        file.take(len).read_to_end(&mut bytes)?;
    } else {
        std::io::Read::by_ref(&mut file)
            .take(END_BYTES)
            .read_to_end(&mut bytes)?;
        let middle = len - 2 * END_BYTES;
        bytes.extend_from_slice(format!("\n[... {middle} bytes ...]\n").as_bytes());
        file.seek(SeekFrom::Start(len - END_BYTES))?;
        file.take(END_BYTES).read_to_end(&mut bytes)?;
    }
    Ok((String::from_utf8_lossy(&bytes).into_owned(), whole))
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod tests;
