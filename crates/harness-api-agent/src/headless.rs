//! One task without a client: `harness-api-agent run --task-file task.md`, for scripts and benchmarks.
//!
//! The same turn loop, prompt and tools as an ACP session. What the client does otherwise happens here: nobody
//! can approve anything, so file changes and commands are applied ([`UNATTENDED`]), and failed model calls are
//! retried here because no hub is there to do it.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::llm::{self, Completion};
use crate::session::{run_turn, Session};
use crate::trajectory::Recorder;
use crate::unattended::AnswerLimit;
use crate::{server, Agent};

/// Permission mode of a headless run. Not offered over ACP (`set_mode` refuses it).
pub const UNATTENDED: &str = "unattended";
const SESSION: &str = "run";
/// Failed model calls in a row before the run gives up.
const RETRIES: u32 = 10;
const WAIT_MAX_SECS: u64 = 60;

/// What a headless run adds to the agent.
pub struct Headless {
    pub trace: Option<Recorder>,
    pub answer: AnswerLimit,
}

#[derive(Debug, PartialEq, Eq)]
struct Options {
    task: String,
    cwd: PathBuf,
    trajectory: Option<PathBuf>,
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let (mut task, mut cwd, mut trajectory) = (None, None, None);
    while let Some(flag) = args.next() {
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--task" => task = Some(value),
            "--task-file" => {
                let text =
                    std::fs::read_to_string(&value).map_err(|e| format!("read {value}: {e}"))?;
                task = Some(text);
            }
            "--cwd" => cwd = Some(PathBuf::from(value)),
            "--trajectory" => trajectory = Some(PathBuf::from(value)),
            other => return Err(format!("unknown option {other}")),
        }
    }
    let cwd = match cwd {
        Some(dir) => dir,
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    Ok(Options {
        task: task
            .filter(|t| !t.trim().is_empty())
            .ok_or("--task or --task-file is required")?,
        cwd,
        trajectory,
    })
}

/// Runs one task to its end. Exit code 0 when the model finished, 1 when the run failed, 2 for wrong options.
#[must_use = "return the exit code from main"]
pub fn run_task(args: impl Iterator<Item = String>) -> ExitCode {
    let options = match options(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("harness-api-agent run: {error}");
            return ExitCode::from(2);
        }
    };
    server::block_on(execute(options))
}

async fn execute(options: Options) -> ExitCode {
    let (out, mut updates) = mpsc::unbounded_channel::<String>();
    let headless = Headless {
        trace: options.trajectory.map(Recorder::new),
        answer: AnswerLimit::default(),
    };
    let agent = match server::agent(out, Some(headless)) {
        Ok(agent) => agent,
        Err(error) => {
            eprintln!("harness-api-agent run: {error}");
            return ExitCode::from(2);
        }
    };
    let log = tokio::spawn(async move {
        while let Some(line) = updates.recv().await {
            if let Some(line) = progress(&line) {
                eprintln!("{line}");
            }
        }
    });
    let mut session = Session::new(options.cwd.to_string_lossy().into_owned(), Vec::new());
    UNATTENDED.clone_into(&mut session.mode);
    let token = CancellationToken::new();
    let result = run_turn(&agent, SESSION, &mut session, json!(options.task), &token).await;
    if let Some(trace) = agent.headless.as_ref().and_then(|h| h.trace.as_ref()) {
        trace.messages(session.folds.base, &session.messages);
        trace.save(&agent.provider);
    }
    drop(agent);
    let _ = tokio::time::timeout(Duration::from_secs(1), log).await;
    match result {
        Ok(_) => {
            if let Some((false, answer)) = session.transcript().last() {
                println!("{answer}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "harness-api-agent run: {}",
                error["message"].as_str().unwrap_or("failed")
            );
            ExitCode::FAILURE
        }
    }
}

impl Agent {
    /// `max_tokens` of the next request.
    pub fn max_tokens(&self) -> u64 {
        let most = self.provider.max_tokens;
        self.headless
            .as_ref()
            .map_or(most, |h| h.answer.tokens(most))
    }

    /// The note for a headless run after an answer that hit `max_tokens`.
    pub fn cut_note(&self, answer: &Completion) -> Option<String> {
        self.headless.as_ref()?.answer.cut(answer)
    }

    /// Adds what happened since the last call to the trajectory file of a headless run.
    pub fn trace(&self, session: &Session, system: &str, tools: &[Value]) {
        if let Some(trace) = self.headless.as_ref().and_then(|h| h.trace.as_ref()) {
            trace.start(system, tools);
            trace.messages(session.folds.base, &session.messages);
            trace.save(&self.provider);
        }
    }
}

/// One log line per tool call and per failed one.
fn progress(line: &str) -> Option<String> {
    let message: Value = serde_json::from_str(line).ok()?;
    let update = message.pointer("/params/update")?;
    let text = |key: &str| update.get(key).and_then(Value::as_str).unwrap_or_default();
    match (text("sessionUpdate"), text("status")) {
        ("tool_call", _) => Some(format!("> {}", text("title"))),
        ("tool_call_update", "failed") => Some("  failed".to_owned()),
        _ => None,
    }
}

/// How long to wait before the next try, `None` when another try cannot help (wrong key, bad request).
fn retry_wait(error: &Value, tried: u32) -> Option<Duration> {
    let data = error.get("data")?;
    let kind = data.get("harnessErrorKind").and_then(Value::as_str)?;
    if tried >= RETRIES || !matches!(kind, "transient" | "quota_exhausted") {
        return None;
    }
    let secs = data
        .get("retryAfterSecs")
        .and_then(Value::as_u64)
        .unwrap_or(2_u64.saturating_pow(tried + 1));
    Some(Duration::from_secs(secs.clamp(1, WAIT_MAX_SECS)))
}

/// [`llm::complete`]; in a headless run failed calls are tried again. Over ACP the hub decides that.
pub async fn complete(
    agent: &Agent,
    session: &str,
    messages: &[Value],
    tools: &[Value],
    token: &CancellationToken,
) -> Result<Completion, Value> {
    let mut tried = 0;
    loop {
        let result = llm::complete(agent, session, messages, tools, token).await;
        let Some(headless) = &agent.headless else {
            return result;
        };
        match result {
            Ok(completion) => {
                if let Some(trace) = &headless.trace {
                    trace.call(&completion);
                }
                if completion.finish_reason.as_deref() != Some("length") {
                    headless.answer.reset();
                }
                return Ok(completion);
            }
            Err(error) => {
                let Some(wait) = retry_wait(&error, tried) else {
                    return Err(error);
                };
                tried += 1;
                eprintln!(
                    "model call failed, try {tried}/{RETRIES} in {} s: {}",
                    wait.as_secs(),
                    error["message"].as_str().unwrap_or_default()
                );
                tokio::time::sleep(wait).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        options(args.iter().map(|a| (*a).to_owned()))
    }

    #[test]
    fn options_need_a_task() {
        let o = parse(&[
            "--task",
            "do it",
            "--cwd",
            "/app",
            "--trajectory",
            "/t.json",
        ])
        .unwrap();
        assert_eq!(o.task, "do it");
        assert_eq!(o.cwd, PathBuf::from("/app"));
        assert_eq!(o.trajectory, Some(PathBuf::from("/t.json")));
        assert!(parse(&["--cwd", "/app"]).is_err());
        assert!(parse(&["--task"]).is_err());
        assert!(parse(&["--task", "x", "--nope", "y"]).is_err());
    }

    #[test]
    fn only_passing_errors_are_retried() {
        let limited =
            json!({"message": "m", "data": {"harnessErrorKind": "transient", "retryAfterSecs": 7}});
        assert_eq!(retry_wait(&limited, 0), Some(Duration::from_secs(7)));
        assert_eq!(retry_wait(&limited, RETRIES), None);
        let quota = json!({"data": {"harnessErrorKind": "quota_exhausted"}});
        assert_eq!(retry_wait(&quota, 1), Some(Duration::from_secs(4)));
        assert_eq!(retry_wait(&quota, 9), Some(Duration::from_secs(60)));
        let key = json!({"message": "Authentication required", "data": {"detail": ""}});
        assert_eq!(retry_wait(&key, 0), None);
    }
}
