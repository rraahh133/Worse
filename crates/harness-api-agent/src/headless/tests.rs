#![allow(clippy::unwrap_used)]

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::thread::JoinHandle;

use super::*;
use crate::{Kind, SystemRole};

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
    let broken = json!({"data": {llm::BROKE_OFF: true}});
    assert_eq!(retry_wait(&broken, 0), Some(Duration::from_secs(2)));
    let key = json!({"message": "Authentication required", "data": {"detail": ""}});
    assert_eq!(retry_wait(&key, 0), None);
}

/// What the provider of a test answers.
enum Answer {
    /// Thinks until the connection is closed.
    Endless,
    /// Thinks this many characters and ends at the output limit.
    Long(usize),
    Text(&'static str),
    /// `write_file` with this path and content.
    Write(&'static str, &'static str),
    Command(&'static str),
    /// `write_file` with this text as its arguments.
    Raw(&'static str),
    /// Takes the request and reports this error inside the answer.
    Broken(&'static str),
    /// Says nothing at all until the connection is closed.
    Silent,
    /// Thinks this many characters, then the same.
    Stuck(usize),
}

/// Thinking an [`Answer::Endless`] gives up after: the agent did not stop it.
const FAR_TOO_MUCH: usize = 5_000_000;

fn event(delta: &Value, finish: Option<&str>) -> String {
    let usage = finish.map(|_| {
        json!({"prompt_tokens": 4_000, "completion_tokens": 50, "prompt_tokens_details": {"cached_tokens": 2_048}})
    });
    let chunk = json!({"choices": [{"delta": delta, "finish_reason": finish}], "usage": usage});
    format!("data: {chunk}\n\n")
}

fn call(tool: &str, arguments: &Value) -> (Value, &'static str) {
    raw_call(tool, &arguments.to_string())
}

fn raw_call(tool: &str, arguments: &str) -> (Value, &'static str) {
    let function = json!({"name": tool, "arguments": arguments});
    let delta = json!({"tool_calls": [{"index": 0, "id": "c", "function": function}]});
    (delta, "tool_calls")
}

/// The characters written, `most` or fewer when the agent closed the connection.
fn think(stream: &mut TcpStream, most: usize) -> usize {
    let mut sent = 0;
    while sent < most {
        let piece = "let me see. ".repeat(20);
        if stream
            .write_all(event(&json!({"reasoning_content": piece}), None).as_bytes())
            .is_err()
        {
            break;
        }
        sent += piece.len();
    }
    sent
}

/// A provider that gives `answers` in this order. Returns its address and, once all are given, every request body
/// with the characters of thinking that were sent for it.
fn provider(answers: Vec<Answer>) -> (String, JoinHandle<Vec<(Value, usize)>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let give = |answer: Answer| {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim().to_ascii_lowercase();
                if let Some(value) = line.strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                if line.is_empty() {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let request: Value = serde_json::from_slice(&body).unwrap();
            if matches!(answer, Answer::Silent) {
                let _ = reader.read(&mut [0]);
                return (request, 0);
            }
            write!(stream, "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n").unwrap();
            let mut sent = 0;
            let (delta, finish) = match answer {
                Answer::Endless => return (request, think(&mut stream, FAR_TOO_MUCH)),
                Answer::Long(most) => {
                    sent = think(&mut stream, most);
                    (json!({}), "length")
                }
                Answer::Silent => unreachable!(),
                Answer::Broken(error) => {
                    write!(stream, "data: {{\"error\":{error}}}\n\n").unwrap();
                    return (request, 0);
                }
                Answer::Stuck(most) => {
                    sent = think(&mut stream, most);
                    let _ = reader.read(&mut [0]);
                    return (request, sent);
                }
                Answer::Text(text) => (json!({"content": text}), "stop"),
                Answer::Write(path, content) => {
                    call("write_file", &json!({"path": path, "content": content}))
                }
                Answer::Command(command) => call("run_command", &json!({"command": command})),
                Answer::Raw(arguments) => raw_call("write_file", arguments),
            };
            let end = event(&delta, Some(finish));
            write!(stream, "{end}data: [DONE]\n\n").unwrap();
            (request, sent)
        };
        answers.into_iter().map(give).collect()
    });
    (url, thread)
}

struct Run {
    /// Request bodies, and the thinking sent for each.
    requests: Vec<(Value, usize)>,
    /// The last answer.
    answer: String,
    trajectory: Value,
    dir: PathBuf,
}

/// Runs `task` in a new directory with a provider that gives `answers`. The directory is a repository when the first
/// command makes it one.
async fn run(name: &str, task: &str, max_tokens: u64, answers: Vec<Answer>) -> Run {
    let dir = std::env::temp_dir().join(format!("harness-headless-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let (base_url, server) = provider(answers);
    let provider = Provider {
        base_url,
        model: "test".into(),
        api_key: "key".into(),
        label: "Test".into(),
        state_dir: None,
        max_tokens,
        prompt_cache: true,
        system_role: SystemRole::System,
        kind: Kind::OpenAi,
        effort: "low".into(),
    };
    let file = dir.join("trajectory.json");
    let headless = Headless {
        trace: Some(Recorder::new(file.clone())),
        last: LastRequest::default(),
        patience: Patience::new(Duration::from_secs(2), Duration::from_secs(4)),
    };
    let (out, _updates) = mpsc::unbounded_channel();
    let agent = server::agent(provider, out, Some(headless)).unwrap();
    let mut session = Session::new(dir.to_string_lossy().into_owned(), Vec::new());
    UNATTENDED.clone_into(&mut session.mode);
    let answer = work(&agent, &mut session, task).await.unwrap();
    let trace = agent.headless.as_ref().unwrap().trace.as_ref().unwrap();
    trace.messages(session.folds.base, &session.messages);
    trace.save(&agent.provider);
    Run {
        requests: server.join().unwrap(),
        answer,
        trajectory: serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap(),
        dir,
    }
}

fn last_message(request: &Value) -> &str {
    let last = request["messages"].as_array().unwrap().last().unwrap();
    last["content"]
        .as_str()
        .or_else(|| last["content"][0]["text"].as_str())
        .unwrap()
}

#[tokio::test]
async fn an_answer_far_beyond_max_tokens_is_closed_and_goes_on_from_its_notes() {
    let run = run(
        "endless",
        "do it",
        1_000,
        vec![
            Answer::Write("a.txt", "one"),
            Answer::Endless,
            Answer::Write("b.txt", "two"),
            Answer::Text("Both files are written."),
        ],
    )
    .await;
    // One effort for all requests.
    for (request, _) in &run.requests {
        assert_eq!(request["reasoning_effort"], "low");
    }
    // The connection was closed: what got through on top of the limit is what the sockets had buffered.
    let sent = run.requests[1].1;
    assert!((6_000..FAR_TOO_MUCH).contains(&sent), "{sent}");
    let notes = last_message(&run.requests[2].0);
    assert!(
        notes.contains("<notes>\nlet me see. let me see."),
        "{notes}"
    );
    assert_eq!(
        std::fs::read_to_string(run.dir.join("b.txt")).unwrap(),
        "two"
    );
    assert_eq!(run.answer, "Both files are written.");
    // The closed answer counts with an estimate, and the file says so.
    let total = &run.trajectory["final_metrics"];
    assert_eq!(total["extra"]["calls_with_estimated_usage"], 1);
    assert!(total["total_prompt_tokens"].as_u64().unwrap() > 4 * 3_900);
    assert!(total["total_completion_tokens"].as_u64().unwrap() > 3 * 50 + 2_000);
    std::fs::remove_dir_all(run.dir).unwrap();
}

#[tokio::test]
async fn an_answer_cut_at_max_tokens_goes_on_from_the_end_of_its_notes() {
    let run = run(
        "cut",
        "do it",
        32_768,
        vec![
            Answer::Long(60_000),
            Answer::Write("a.txt", "one"),
            Answer::Text("Done."),
        ],
    )
    .await;
    assert_eq!(run.requests[0].1, 60_000, "the provider ended it");
    let notes = last_message(&run.requests[1].0);
    assert!(
        notes.starts_with("do it\n\n[Harness]") && notes.contains("<notes>\n[...]\n"),
        "{notes}"
    );
    assert!((20_000..21_000).contains(&notes.len()), "{}", notes.len());
    assert_eq!(run.answer, "Done.");
    // Nothing is estimated: the provider reported all of it.
    let total = &run.trajectory["final_metrics"];
    assert_eq!(total["total_completion_tokens"], 3 * 50);
    assert_eq!(total.get("extra"), None);
    std::fs::remove_dir_all(run.dir).unwrap();
}

#[tokio::test]
async fn changes_left_out_of_the_commit_the_task_asks_for_come_back() {
    let run = run(
        "commit",
        "Write a.txt and b.txt and commit everything.",
        32_768,
        vec![
            Answer::Command("git init -q ."),
            Answer::Write("a.txt", "one"),
            Answer::Command("git add a.txt; git -c commit.gpgsign=false commit -q -m a"),
            Answer::Write("b.txt", "two"),
            Answer::Text("Both files are written."),
            Answer::Command("git add b.txt; git -c commit.gpgsign=false commit -q -m b"),
            Answer::Text("Committed."),
        ],
    )
    .await;
    let note = last_message(&run.requests[5].0);
    assert!(
        note.starts_with("[Harness] The task asks for a commit") && note.contains("\n?? b.txt\n"),
        "{note}"
    );
    assert!(!note.contains("a.txt"), "{note}");
    // The history before the note is the same, so that the provider's cache still holds it. Only the marker for
    // the end of the cached part moves on.
    let messages = |n: usize| {
        let list = run.requests[n].0["messages"].as_array().unwrap();
        let text = |m: &Value| (m["role"].clone(), llm::content_text(m.get("content")));
        list.iter().map(text).collect::<Vec<_>>()
    };
    assert!(messages(5).starts_with(&messages(4)));
    assert_eq!(run.answer, "Both files are written.\n\nCommitted.");
    std::fs::remove_dir_all(run.dir).unwrap();
}

#[tokio::test]
async fn arguments_that_are_not_quite_json_run_and_never_go_back_as_they_were() {
    let run = run(
        "raw",
        "do it",
        1_000,
        vec![
            Answer::Raw("{\"path\": \"a.txt\", \"content\": \"one\n\ttwo\n\"}"),
            Answer::Raw("{\"path\": \"b.txt\", \"content\": \"on"),
            Answer::Text("Done."),
        ],
    )
    .await;
    let written = std::fs::read_to_string(run.dir.join("a.txt")).unwrap();
    assert_eq!(written, "one\n\ttwo\n");
    assert!(!run.dir.join("b.txt").exists());
    let last = &run.requests[2].0;
    assert!(last_message(last).contains("arguments are not valid JSON"));
    let sent = last["messages"].as_array().unwrap().iter();
    let sent: Vec<Value> = sent
        .filter_map(|m| m["tool_calls"][0]["function"]["arguments"].as_str())
        .map(|arguments| serde_json::from_str(arguments).unwrap())
        .collect();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["content"], "one\n\ttwo\n");
    std::fs::remove_dir_all(run.dir).unwrap();
}

#[tokio::test]
async fn a_provider_that_says_nothing_or_breaks_off_is_asked_again() {
    let silent = run(
        "silent",
        "do it",
        1_000,
        vec![Answer::Silent, Answer::Text("Done.")],
    );
    let stuck = run(
        "stuck",
        "do it",
        1_000,
        vec![Answer::Stuck(400), Answer::Text("Done.")],
    );
    let broken = run(
        "broken",
        "do it",
        1_000,
        vec![
            Answer::Broken(r#"{"message":"upstream failed"}"#),
            Answer::Text("Done."),
        ],
    );
    for run in <[Run; 3]>::from(tokio::join!(silent, stuck, broken)) {
        assert_eq!(run.answer, "Done.");
        // The same request again: nothing of the lost answer is in it.
        assert_eq!(run.requests.len(), 2);
        assert_eq!(run.requests[0].0, run.requests[1].0);
        std::fs::remove_dir_all(run.dir).unwrap();
    }
}
