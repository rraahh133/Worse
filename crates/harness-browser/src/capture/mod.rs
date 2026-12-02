//! Network capture of Harness's own browser (what HTTP Toolkit shows, without a proxy): every request of every
//! tab, popup, frame and worker with headers (cookies included) and bodies, kept under
//! `<home>/browser/capture`. The app and every browser MCP server run [`record`]; a lock lets only one of them
//! record at a time, so the log has one writer.

#[cfg(test)]
mod e2e;
mod recorder;
pub mod report;
pub mod store;

use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::cdp::Cdp;
use crate::launch;

/// The recorder rewrites its lock this often; an older lock belongs to a process that is gone.
const BEAT: Duration = Duration::from_secs(2);
const STALE: Duration = Duration::from_secs(8);

fn lock_file(home: &Path) -> std::path::PathBuf {
    store::dir(home).join("recorder.lock")
}

/// Takes (or refreshes) the recorder lock; false while another live process holds it.
fn hold_lock(home: &Path, mine: &str) -> bool {
    let file = lock_file(home);
    let held = std::fs::read_to_string(&file).unwrap_or_default();
    let fresh = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < STALE);
    if fresh && !held.is_empty() && held != mine {
        return false;
    }
    let _ = std::fs::create_dir_all(store::dir(home));
    std::fs::write(&file, mine).is_ok()
}

fn release(home: &Path, mine: &str) {
    if std::fs::read_to_string(lock_file(home)).unwrap_or_default() == mine {
        let _ = std::fs::remove_file(lock_file(home));
    }
}

/// Records while recording is on and the browser runs; returns never. Call it on a runtime that has time.
pub async fn record(home: &Path) {
    let mine = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if !store::is_on(home) || !hold_lock(home, &mine) {
            continue;
        }
        let Some(url) = launch::running(home).await else {
            continue;
        };
        let Ok((cdp, mut events)) = Cdp::connect(&url).await else {
            continue;
        };
        let mut recorder = recorder::Recorder::new(&cdp, home);
        if recorder.start().await.is_err() {
            continue;
        }
        let beat = async {
            loop {
                tokio::time::sleep(BEAT).await;
                if !hold_lock(home, &mine) {
                    return;
                }
            }
        };
        tokio::select! {
            () = recorder.run(&mut events) => {}
            () = beat => {}
        }
        drop(recorder);
        drop(cdp);
        release(home, &mine);
    }
}

/// Starts [`record`] on a thread of its own (for the app).
pub fn spawn(home: std::path::PathBuf) {
    std::thread::spawn(move || {
        if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            runtime.block_on(record(&home));
        }
    });
}
