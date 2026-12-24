//! One Harness per data folder.
//!
//! The running app holds a lock on `<HARNESS_HOME>/instance.lock`; the system releases it when the process
//! ends, also after a crash. A second start asks the running one to come to the front
//! (`<HARNESS_HOME>/instance.show`, holding the folder to open or nothing) and exits.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Timer, TimerMode};

const LOCK: &str = "instance.lock";
const SHOW: &str = "instance.show";
/// How often the running app looks for a request.
const POLL: Duration = Duration::from_millis(300);
/// Longer than the shutdown watchdog in `lib.rs` (8 s): a start right after closing, or the restart for an
/// update, waits for the old process to end.
const WAIT: Duration = Duration::from_secs(20);

pub(crate) enum Start {
    /// This process owns the data folder while the file lives (`None`: the folder cannot be locked).
    Run(Option<File>),
    /// The running Harness took the request.
    Shown,
    /// Another process holds the folder but neither answers nor ends.
    Stuck,
}

// 修复：两个 Harness 共用一个数据目录时，各自在内存里记轮次序号，旧进程写入时报
// “UNIQUE constraint failed: turns.session_id, turns.seq”，并且互相抢 7878 端口。每个数据目录只允许一个。
pub(crate) fn acquire(home: &Path, folder: Option<&Path>) -> Start {
    acquire_within(home, folder, WAIT)
}

// `File::try_lock` is newer than the workspace MSRV, but this app already needs a newer Rust through Slint.
#[allow(clippy::incompatible_msrv)]
fn acquire_within(home: &Path, folder: Option<&Path>, wait: Duration) -> Start {
    let show = home.join(SHOW);
    let file = std::fs::create_dir_all(home).and_then(|()| {
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(home.join(LOCK))
    });
    let file = match file {
        Ok(file) => file,
        Err(error) => {
            eprintln!("harness-slint: cannot open the instance lock: {error}");
            return Start::Run(None);
        }
    };
    let deadline = Instant::now() + wait;
    let mut asked = false;
    loop {
        match file.try_lock() {
            Ok(()) => {
                let _ = std::fs::remove_file(&show);
                return Start::Run(Some(file));
            }
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => {
                eprintln!("harness-slint: this data folder cannot be locked: {error}");
                return Start::Run(None);
            }
        }
        if asked && !show.exists() {
            return Start::Shown;
        }
        if !asked {
            asked = request(home, folder).is_ok();
        }
        if Instant::now() >= deadline {
            let _ = std::fs::remove_file(&show);
            return Start::Stuck;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Written aside and renamed, so the running app never reads half a path.
fn request(home: &Path, folder: Option<&Path>) -> std::io::Result<()> {
    let text = folder.map(|f| f.to_string_lossy().into_owned());
    let temp = home.join(format!("{SHOW}.{}", std::process::id()));
    std::fs::write(&temp, text.unwrap_or_default())?;
    std::fs::rename(&temp, home.join(SHOW))
}

/// Takes a waiting request: the folder to open, or an empty path to only come to the front.
fn take(home: &Path) -> Option<PathBuf> {
    let show = home.join(SHOW);
    let text = std::fs::read_to_string(&show).ok()?;
    std::fs::remove_file(&show).ok()?;
    Some(PathBuf::from(text))
}

/// Answers later starts while the window lives. Keep the returned timer.
pub(crate) fn listen(window: &crate::ui::AppWindow, home: &Path) -> Timer {
    let timer = Timer::default();
    let weak = window.as_weak();
    let home = home.to_path_buf();
    timer.start(TimerMode::Repeated, POLL, move || {
        let Some(window) = weak.upgrade() else {
            return;
        };
        if let Some(folder) = take(&home) {
            crate::machine_overlay::raise(&window);
            if folder.is_dir() {
                crate::bridge::open_folder(folder);
            }
        }
    });
    timer
}

/// Tells the user why nothing opened.
pub(crate) fn report_stuck() {
    let text =
        "Harness is already running but does not respond. End it (Task Manager on Windows), \
                then open Harness again.";
    eprintln!("harness-slint: {text}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("Harness")
        .set_description(text)
        .show();
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{acquire_within, take, Duration, Start, SHOW};

    fn home() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("harness-instance-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn second_start_hands_over_its_folder() {
        let dir = home();
        let first = acquire_within(&dir, None, Duration::ZERO);
        assert!(matches!(first, Start::Run(Some(_))));
        let (at, folder) = (dir.clone(), dir.join("project"));
        let asked = folder.clone();
        let second =
            std::thread::spawn(move || acquire_within(&at, Some(&asked), Duration::from_secs(20)));
        let taken = loop {
            if let Some(taken) = take(&dir) {
                break taken;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(taken, folder);
        assert!(matches!(second.join().unwrap(), Start::Shown));
        drop(first);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn waits_for_a_closing_app_and_reports_a_stuck_one() {
        let dir = home();
        let first = acquire_within(&dir, None, Duration::ZERO);
        let stuck = acquire_within(&dir, None, Duration::from_millis(200));
        assert!(matches!(stuck, Start::Stuck));
        assert!(!dir.join(SHOW).exists());
        let at = dir.clone();
        let next = std::thread::spawn(move || acquire_within(&at, None, Duration::from_secs(20)));
        std::thread::sleep(Duration::from_millis(300));
        drop(first);
        assert!(matches!(next.join().unwrap(), Start::Run(Some(_))));
        // The request that nobody took must not raise the new window.
        assert!(!dir.join(SHOW).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
