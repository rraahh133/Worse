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
use crate::unattended::{self, Commit, LastRequest, Patience};
use crate::{server, Agent, Provider};

/// Permission mode of a headless run. Not offered over ACP (`set_mode` refuses it).
pub const UNATTENDED: &str = "unattended";
const SESSION: &str = "run";
/// Failed model calls in a row before the run gives up.
const RETRIES: u32 = 10;
const WAIT_MAX_SECS: u64 = 60;

/// What a headless run adds to the agent.
pub struct Headless {
    pub trace: Option<Recorder>,
    pub last: LastRequest,
    pub patience: Patience,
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
        last: LastRequest::default(),
        patience: Patience::default(),
    };
    let agent = match server::agent(Provider::from_env(), out, Some(headless)) {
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
    let result = work(&agent, &mut session, &options.task).await;
    if let Some(trace) = agent.headless.as_ref().and_then(|h| h.trace.as_ref()) {
        trace.messages(session.folds.base, &session.messages);
        trace.save(&agent.provider);
    }
    drop(agent);
    let _ = tokio::time::timeout(Duration::from_secs(1), log).await;
    match result {
        Ok(answer) => {
            println!("{answer}");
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

/// Works on `task` until the model is done with it, and once more when it left something out of the commit the task
/// asks for. Returns what it said at the end.
async fn work(agent: &Agent, session: &mut Session, task: &str) -> Result<String, Value> {
    let token = CancellationToken::new();
    let cwd = PathBuf::from(&session.cwd);
    let commit = Commit::asked(task, &cwd).await;
    run_turn(agent, SESSION, session, json!(task), &token).await?;
    let mut answer = last_answer(session);
    let note = match commit {
        Some(commit) => commit.missing(&cwd).await,
        None => None,
    };
    if let Some(note) = note {
        run_turn(agent, SESSION, session, json!(note), &token).await?;
        answer = format!("{answer}\n\n{}", last_answer(session));
    }
    Ok(answer)
}

fn last_answer(session: &Session) -> String {
    match session.transcript().pop() {
        Some((false, answer)) => answer,
        _ => String::new(),
    }
}

impl Agent {
    /// Whether an answer that has only thought so far is stopped. Never over ACP: there the user can.
    pub fn thought_enough(&self, thinking: &str) -> bool {
        self.headless.is_some() && unattended::endless(thinking, self.provider.max_tokens)
    }

    /// How long the provider may say nothing in a headless run. `thinking`: this answer has shown some.
    pub fn patience(&self, thinking: bool) -> Option<Duration> {
        self.headless.as_ref().map(|h| h.patience.wait(thinking))
    }

    /// The provider was silent for longer than that.
    pub fn gave_up(&self) {
        if let Some(headless) = &self.headless {
            headless.patience.give_up();
        }
    }

    /// The note for a headless run after an answer that was stopped or hit `max_tokens`.
    pub fn cut_note(&self, answer: &Completion) -> Option<String> {
        self.headless
            .as_ref()
            .and_then(|_| unattended::cut_note(answer))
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
    let kind = data.get("harnessErrorKind").and_then(Value::as_str);
    let passes = matches!(kind, Some("transient" | "quota_exhausted"))
        || data.get(llm::BROKE_OFF) == Some(&json!(true));
    if tried >= RETRIES || !passes {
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
            Ok(mut completion) => {
                headless
                    .last
                    .measure(&mut completion, llm::request_size(messages, tools));
                if completion.stopped {
                    eprintln!(
                        "closed an answer far beyond max_tokens: {} characters of thinking",
                        completion.reasoning.len()
                    );
                }
                if let Some(trace) = &headless.trace {
                    trace.call(&completion);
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
mod tests;
