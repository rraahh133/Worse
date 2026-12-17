//! Long `run_command` calls of the web AI apps. `ChatGPT` and `Gemini` give up on a tool call after about 60 s,
//! while the API agent's `run_command` may run 120 s by default and up to 600 s. So the command runs in a
//! task; the call answers after [`WAIT_SECS`] with an id, and `command_output` waits for the rest. The output
//! text is the agent's own once the command ends.

use std::collections::HashMap;
use std::path::PathBuf;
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

async fn wait(id: String, mut job: Job) -> (bool, String) {
    match tokio::time::timeout(Duration::from_secs(WAIT_SECS), &mut job.task).await {
        Ok(Ok(result)) => result,
        Ok(Err(e)) => (false, format!("the command task failed: {e}")),
        Err(_) => {
            let secs = job.started.elapsed().as_secs();
            let full = with_jobs(|jobs| {
                if jobs.len() >= JOBS_MAX {
                    return true;
                }
                jobs.insert(id.clone(), job);
                false
            });
            if full {
                return (
                    false,
                    "too many commands are still running; wait for one with command_output".into(),
                );
            }
            (
                true,
                format!(
                    "still running after {secs} s (command id {id}). Call command_output with this id to wait for \
                     the rest; the command keeps running until it ends or reaches its timeout_secs."
                ),
            )
        }
    }
}

/// Starts the agent's `run_command` in `root` and waits up to [`WAIT_SECS`].
pub(crate) async fn run(root: PathBuf, args: &Value) -> (bool, String) {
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
}
