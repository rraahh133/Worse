//! Long `run_command` calls of the web AI apps. `ChatGPT` and `Gemini` give up on a tool call after about 60 s,
//! while the API agent's `run_command` may run 120 s by default and up to 600 s. So the command runs in a
//! task; the call answers after [`WAIT_SECS`] with an id, and `command_output` waits for the rest. The output
//! text is the agent's own once the command ends.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use harness_api_agent::builtin;
use serde_json::Value;
use tokio::task::JoinHandle;

/// How long one tool call waits for the command.
pub(crate) const WAIT_SECS: u64 = 40;
/// The agent's `run_command` limit.
const MAX_SECS: u64 = 600;
/// Unclaimed jobs are stopped after this long (a command killed on drop).
const KEEP: Duration = Duration::from_secs(15 * 60);
const JOBS_MAX: usize = 8;

struct Job {
    task: JoinHandle<(bool, String)>,
    started: Instant,
}

static JOBS: Mutex<Option<HashMap<String, Job>>> = Mutex::new(None);

/// Commands a call is waiting for right now; they are not in [`JOBS`].
static WAITING: AtomicUsize = AtomicUsize::new(0);

/// A command while a call waits for it. Whatever ends the wait (time is up, the web app hangs up), an unfinished
/// command goes back to [`JOBS`]: it stays countable, and `command_output` finds it.
struct Held {
    id: String,
    job: Option<Job>,
}

impl Held {
    fn new(id: String, job: Job) -> Self {
        WAITING.fetch_add(1, Ordering::Relaxed);
        Self { id, job: Some(job) }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        WAITING.fetch_sub(1, Ordering::Relaxed);
        // 以前满员或连接断开时直接丢掉句柄：命令继续跑，却再也没有 id 能取到或停掉它。
        if let Some(job) = self.job.take() {
            let id = std::mem::take(&mut self.id);
            with_jobs(|jobs| jobs.insert(id, job));
        }
    }
}

fn with_jobs<T>(f: impl FnOnce(&mut HashMap<String, Job>) -> T) -> T {
    let mut slot = JOBS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let jobs = slot.get_or_insert_with(HashMap::new);
    // 超时没人取的任务直接中止（子进程 kill_on_drop 随之结束）。
    jobs.retain(|_, job| {
        let keep = job.started.elapsed() < KEEP;
        if !keep {
            job.task.abort();
        }
        keep
    });
    f(jobs)
}

async fn wait(id: String, job: Job) -> (bool, String) {
    let started = job.started;
    let mut held = Held::new(id, job);
    let Some(job) = held.job.as_mut() else {
        return (false, "the command task is gone".into());
    };
    match tokio::time::timeout(Duration::from_secs(WAIT_SECS), &mut job.task).await {
        Ok(result) => {
            held.job = None;
            result.unwrap_or_else(|e| (false, format!("the command task failed: {e}")))
        }
        Err(_) => (
            true,
            format!(
                "still running after {} s (command id {}). Call command_output with this id to wait for the rest; \
                 the command keeps running until it ends or reaches its timeout_secs.",
                started.elapsed().as_secs(),
                held.id
            ),
        ),
    }
}

/// Commands still running, waited for or not.
fn running() -> usize {
    with_jobs(|jobs| jobs.values().filter(|j| !j.task.is_finished()).count())
        + WAITING.load(Ordering::Relaxed)
}

/// Starts the agent's `run_command` in `root` and waits up to [`WAIT_SECS`].
pub(crate) async fn run(root: PathBuf, args: &Value) -> (bool, String) {
    let running = running();
    if running >= JOBS_MAX {
        return (
            false,
            format!("{running} commands are still running; wait for one with command_output first"),
        );
    }
    let args = args.clone();
    let task =
        tokio::spawn(async move { builtin::run("run_command", &args, &root, MAX_SECS).await });
    let id = super::oauth::random_token()
        .chars()
        .take(8)
        .collect::<String>();
    wait(
        id,
        Job {
            task,
            started: Instant::now(),
        },
    )
    .await
}

/// `command_output`: waits up to [`WAIT_SECS`] more for a command `run` left running.
pub(crate) async fn output(args: &Value) -> Result<String, String> {
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("id is required")?
        .to_owned();
    let job = with_jobs(|jobs| jobs.remove(&id)).ok_or_else(|| {
        format!(
            "no running command with id {id} (it finished and was already returned, or expired)"
        )
    })?;
    match wait(id, job).await {
        (true, text) => Ok(text),
        (false, text) => Err(text),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    #[tokio::test]
    async fn quick_commands_answer_at_once() {
        let (ok, text) = super::run(std::env::temp_dir(), &json!({"command": "echo hi"})).await;
        assert!(
            ok && text.starts_with("exit code: 0") && text.contains("hi"),
            "{text}"
        );
        assert!(super::output(&json!({"id": "nope"})).await.is_err());
    }

    #[tokio::test]
    async fn a_command_the_app_hung_up_on_is_still_known() {
        let sleep = if cfg!(windows) {
            "Start-Sleep 5; echo done"
        } else {
            "sleep 5; echo done"
        };
        let id = "hung-up".to_owned();
        let root = std::env::temp_dir();
        let task = tokio::spawn(async move {
            harness_api_agent::builtin::run("run_command", &json!({"command": sleep}), &root, 60)
                .await
        });
        let job = super::Job {
            task,
            started: std::time::Instant::now(),
        };
        let call = super::wait(id.clone(), job);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(200), call)
                .await
                .is_err()
        );
        assert!(super::running() >= 1);
        let (_, text) = (true, super::output(&json!({"id": id})).await.unwrap());
        assert!(text.contains("done"), "{text}");
    }
}
