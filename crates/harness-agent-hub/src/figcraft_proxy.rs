//! Lazy FigCraft MCP server (`<exe> --figcraft-mcp <figcraft-cli> <port> <cwd>`).
//!
//! 修复：以前每个新会话都会先打开 FigCraft 窗口（`--attach` 要求窗口已在监听端口），即使 agent 根本没用到 FigCraft。
//! 现在由无窗口的 headless 会话回答 `initialize` / `tools/list`（工具列表与窗口模式相同），第一次 `tools/call`
//! 时才打开窗口，改用 `--attach` 会话并重放 `initialize`，之后所有消息都转给它。窗口打不开时继续用 headless 会话。

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::figcraft::{args, listening, start_app, Setup};

/// Id of the replayed `initialize` request; its reply is not passed on.
const INIT_ID: &str = "harness-figcraft-proxy-init";
const INITIALIZED: &str = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

type Out = Arc<Mutex<std::io::Stdout>>;

struct Session {
    child: Child,
    stdin: ChildStdin,
    /// Requests sent and not answered yet.
    pending: Arc<AtomicIsize>,
}

impl Session {
    fn send(&mut self, line: &str) -> bool {
        if kind(line) == Kind::Request {
            self.pending.fetch_add(1, Ordering::SeqCst);
        }
        writeln!(self.stdin, "{line}").is_ok() && self.stdin.flush().is_ok()
    }

    /// Waits (bounded) until every request sent to this session has its reply, so switching loses none.
    fn drain(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.pending.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The CLI process is still running.
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs the proxy until the agent closes stdin.
pub fn run(args_in: impl IntoIterator<Item = String>) -> ExitCode {
    let mut it = args_in.into_iter();
    let (Some(cli), Some(port), Some(cwd)) = (
        it.next().map(PathBuf::from),
        it.next().and_then(|p| p.parse::<u16>().ok()),
        it.next(),
    ) else {
        eprintln!("usage: --figcraft-mcp <figcraft-cli> <port> <cwd>");
        return ExitCode::FAILURE;
    };
    let setup = Setup {
        cli,
        port,
        headless: false,
    };
    let out: Out = Arc::new(Mutex::new(std::io::stdout()));
    let headless = Setup {
        headless: true,
        ..setup.clone()
    };
    let started = spawn(&setup.cli, &args(&headless, &cwd), &out, false)
        .ok()
        .map(|session| (session, false))
        .or_else(|| go_live(&setup, &cwd, None, &out).map(|session| (session, true)));
    let Some((mut session, mut live)) = started else {
        eprintln!("harness figcraft-mcp: cannot start {}", setup.cli.display());
        return ExitCode::FAILURE;
    };
    let mut init: Option<String> = None;
    let mut stamp = live.then(|| control_stamp(setup.port)).flatten();
    for line in std::io::stdin().lock().lines() {
        let Ok(text) = line else { break };
        let method = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|m| m.get("method").and_then(Value::as_str).map(str::to_owned));
        match method.as_deref() {
            Some("initialize") => init = Some(text.clone()),
            // 修复：FigCraft 每次打开窗口都会写新的 control token；已附加的会话还拿着旧 token，之后的调用全部失败。
            // 现在每次调用前检查：窗口没在监听、token 文件变了或 CLI 已退出，就重新打开/附加（读到新 token）。
            Some("tools/call")
                if !live
                    || !listening(setup.port)
                    || control_stamp(setup.port) != stamp
                    || !session.alive() =>
            {
                live = true;
                if let Some(next) = go_live(&setup, &cwd, init.as_deref(), &out) {
                    session.drain();
                    std::mem::replace(&mut session, next).stop();
                    stamp = control_stamp(setup.port);
                }
            }
            _ => {}
        }
        if !session.send(&text) {
            break;
        }
    }
    session.stop();
    ExitCode::SUCCESS
}

/// Opens the FigCraft window and attaches a session to it, replaying the agent's `initialize`.
fn go_live(setup: &Setup, cwd: &str, init: Option<&str>, out: &Out) -> Option<Session> {
    if let Err(error) = start_app(setup) {
        eprintln!("harness figcraft-mcp: {error}");
        return None;
    }
    let mut session = spawn(&setup.cli, &args(setup, cwd), out, true).ok()?;
    if let Some(init) = init {
        let mut request: Value = serde_json::from_str(init).ok()?;
        request["id"] = Value::from(INIT_ID);
        if !(session.send(&request.to_string()) && session.send(INITIALIZED)) {
            session.stop();
            return None;
        }
    }
    Some(session)
}

/// FigCraft's control folder: `%APPDATA%/FigCraft/control`, `~/Library/Application Support/FigCraft/control`,
/// else `$XDG_CONFIG_HOME/FigCraft/control` (default `~/.config`).
fn control_dir() -> Option<PathBuf> {
    let env = |key: &str| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        env("APPDATA")?
    } else if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Application Support")
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))?
    };
    Some(base.join("FigCraft").join("control"))
}

/// When and how big the window's `<port>.token` is: it changes each time the window starts with a new token.
/// Only metadata is read, never the token itself.
fn control_stamp(port: u16) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(control_dir()?.join(format!("{port}.token"))).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Starts `figcraft-cli` and copies its stdout lines to ours (minus the replayed `initialize` reply).
fn spawn(cli: &Path, args: &[String], out: &Out, skip_init: bool) -> std::io::Result<Session> {
    let mut command = Command::new(cli);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console window for the CLI.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn()?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return Err(std::io::Error::other("figcraft-cli has no pipes"));
    };
    let out = Arc::clone(out);
    let pending = Arc::new(AtomicIsize::new(0));
    let answered = Arc::clone(&pending);
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if kind(&line) == Kind::Reply {
                answered.fetch_sub(1, Ordering::SeqCst);
            }
            if skip_init && is_init_reply(&line) {
                continue;
            }
            let Ok(mut out) = out.lock() else { break };
            if writeln!(out, "{line}").is_err() || out.flush().is_err() {
                break;
            }
        }
    });
    Ok(Session {
        child,
        stdin,
        pending,
    })
}

#[derive(Debug, PartialEq, Eq)]
enum Kind {
    Request,
    Reply,
    Other,
}

/// JSON-RPC request (id + method), reply (id, no method) or anything else (notification, junk).
fn kind(line: &str) -> Kind {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Kind::Other;
    };
    match (
        v.get("id").is_some_and(|id| !id.is_null()),
        v.get("method").is_some(),
    ) {
        (true, true) => Kind::Request,
        (true, false) => Kind::Reply,
        _ => Kind::Other,
    }
}

fn is_init_reply(line: &str) -> bool {
    serde_json::from_str::<Value>(line)
        .is_ok_and(|v| v.get("id").and_then(Value::as_str) == Some(INIT_ID))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_replayed_initialize_reply_is_dropped() {
        assert!(super::is_init_reply(
            r#"{"jsonrpc":"2.0","id":"harness-figcraft-proxy-init","result":{}}"#
        ));
        assert!(!super::is_init_reply(
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#
        ));
        assert!(!super::is_init_reply("not json"));
        assert_eq!(
            super::kind(r#"{"id":2,"method":"tools/list"}"#),
            super::Kind::Request
        );
        assert_eq!(super::kind(r#"{"id":2,"result":{}}"#), super::Kind::Reply);
        assert_eq!(
            super::kind(r#"{"method":"notifications/initialized"}"#),
            super::Kind::Other
        );
    }
}
