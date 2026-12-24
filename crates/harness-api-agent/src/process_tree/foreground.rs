//! Stopping what a command waits for while the jobs it started with `&` go on (Unix).

use std::time::Duration;

use nix::sys::signal::{kill, killpg, Signal};
use nix::unistd::Pid;
use tokio::process::Child;

/// How long the foreground may take to end after Ctrl+C.
const GRACE: Duration = Duration::from_secs(2);

/// Ends every process of the group that `pid` leads.
pub(super) fn kill_group(pid: u32) -> bool {
    i32::try_from(pid).is_ok_and(|pid| killpg(Pid::from_raw(pid), Signal::SIGKILL).is_ok())
}

/// Ctrl+C for the whole group, then a kill for what is left of the foreground. A shell without a terminal
/// starts `cmd &` with Ctrl+C ignored, which is also how such a job is told apart here.
pub(super) async fn stop(child: &mut Child) {
    let Some(group) = child.id().and_then(|id| i32::try_from(id).ok()) else {
        return;
    };
    let _ = killpg(Pid::from_raw(group), Signal::SIGINT);
    let _ = tokio::time::timeout(GRACE, child.wait()).await;
    if cfg!(target_os = "linux") {
        for pid in members(group) {
            if !ignores_interrupt(pid) {
                let _ = kill(Pid::from_raw(pid), Signal::SIGKILL);
            }
        }
    } else {
        let _ = killpg(Pid::from_raw(group), Signal::SIGKILL);
    }
    let _ = child.kill().await;
}

/// The processes of `group`, from `/proc/<pid>/stat` (`pid (name) state parent group ...`).
fn members(group: i32) -> Vec<i32> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .filter(|pid| {
            std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
                stat.rsplit_once(')')
                    .and_then(|(_, rest)| rest.split_whitespace().nth(2)?.parse::<i32>().ok())
                    == Some(group)
            })
        })
        .collect()
}

fn ignores_interrupt(pid: i32) -> bool {
    const INTERRUPT: u64 = 1 << 1;
    std::fs::read_to_string(format!("/proc/{pid}/status")).is_ok_and(|status| {
        status
            .lines()
            .find_map(|line| line.strip_prefix("SigIgn:"))
            .and_then(|mask| u64::from_str_radix(mask.trim(), 16).ok())
            .is_some_and(|mask| mask & INTERRUPT != 0)
    })
}
