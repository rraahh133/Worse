//! Keeps the project's Graphify graph current in the background (recall config `graphAuto`, on by default):
//! an existing graph is rebuilt with the same code-only `graphify update` as "Update graph" once it falls
//! behind the code, so agents do not query a stale picture of the project.
//!
//! Behind = the last commit is newer than `graph.json`, or the graph is a day old (projects without git, and
//! uncommitted work). A project without a graph is left alone: the first build stays the user's choice.

use std::path::Path;
use std::time::{Duration, SystemTime};

use harness_agent_hub::{graphify, recall};

use super::{build_command, run, spawn, Ctx, Ordering, Step};

/// First look after start, then every this often.
const FIRST: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(5 * 60);
/// A graph older than this is rebuilt even without a new commit.
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// After a failed automatic build, wait this long before trying again.
const BACKOFF: Duration = Duration::from_secs(6 * 60 * 60);

pub(super) fn start(ctx: &Ctx) {
    let ctx = ctx.clone();
    spawn(move || {
        std::thread::sleep(FIRST);
        let mut failed_at: Option<SystemTime> = None;
        loop {
            if due(&ctx, failed_at) {
                let workspace = ctx.root();
                let steps: Vec<Step> = vec![Box::new(move || build_command(&workspace, true))];
                run(
                    &ctx,
                    steps,
                    "The graph was updated automatically.",
                    "Automatic graph update failed",
                );
                // `run` works on its own thread; wait for it, then note a failure (the graph did not change).
                let before = graph_time(&ctx.root());
                while ctx.busy.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_secs(2));
                }
                if graph_time(&ctx.root()) == before {
                    failed_at = Some(SystemTime::now());
                }
            }
            std::thread::sleep(EVERY);
        }
    });
}

/// Whether the graph of the current project should be rebuilt now.
fn due(ctx: &Ctx, failed_at: Option<SystemTime>) -> bool {
    if !recall::Store::new(&ctx.home).config().graph_auto || ctx.busy.load(Ordering::SeqCst) {
        return false;
    }
    if failed_at.is_some_and(|at| at.elapsed().is_ok_and(|e| e < BACKOFF)) {
        return false;
    }
    let root = ctx.root();
    let Some(built) = graph_time(&root) else {
        return false;
    };
    if graphify::cli().is_none() {
        return false;
    }
    last_commit(&root).is_some_and(|commit| commit > built)
        || built.elapsed().is_ok_and(|age| age > MAX_AGE)
}

fn graph_time(root: &Path) -> Option<SystemTime> {
    std::fs::metadata(graphify::paths(root).graph)
        .and_then(|m| m.modified())
        .ok()
}

/// Commit time of `HEAD`, when `root` is a git work tree.
fn last_commit(root: &Path) -> Option<SystemTime> {
    let mut command = std::process::Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args(["log", "-1", "--format=%ct"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().ok().filter(|o| o.status.success())?;
    let secs: u64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .ok()?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(secs))
}
