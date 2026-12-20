//! Sign-in for store agents (`docs/plans/agent-store.md` phase 4). A separate short-lived process is asked
//! for its ACP `authMethods`; a Terminal Auth method opens a console running the agent's login, any other
//! method is run with ACP `authenticate` (the agent stores the login itself, usually after a browser step).

use std::time::Duration;

use harness_core_api::{ApiError, ApiResult, AuthMethod, SignInState};
use serde_json::{json, Value};

use super::installed::Record;
use crate::acp::{AcpConnection, ACP_PROTOCOL_VERSION};

mod opencode;

const INIT_TIMEOUT: Duration = Duration::from_secs(60);
/// Browser sign-ins wait for the user.
const AUTH_TIMEOUT: Duration = Duration::from_secs(300);

/// The console a Terminal Auth method runs: program, arguments and environment.
type Console = (String, Vec<String>, Vec<(String, String)>);

/// A parsed `authMethods` entry plus the console command of a Terminal Auth method.
struct Method {
    view: AuthMethod,
    terminal: Option<Console>,
}

/// Lists the methods (`method: None`) or runs one.
pub(super) async fn sign_in(record: &Record, method: Option<&str>) -> ApiResult<SignInState> {
    let program = crate::agents::resolve_program(&record.program)
        .ok_or_else(|| ApiError::AgentUnavailable(format!("{} was not found", record.program)))?;
    let env = crate::tools::with_path(&env_of(record));
    let connection = AcpConnection::spawn(&program, &record.args, &env, 0, Box::new(|| {}))
        .map_err(|e| ApiError::AgentUnavailable(format!("failed to start: {e}")))?;
    let result = run(&connection, record, method).await;
    connection.shutdown().await;
    result
}

fn env_of(record: &Record) -> Vec<(String, String)> {
    record
        .env
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

async fn run(
    connection: &AcpConnection,
    record: &Record,
    method: Option<&str>,
) -> ApiResult<SignInState> {
    let params = json!({
        "protocolVersion": ACP_PROTOCOL_VERSION,
        "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false,
            "auth": {"terminal": true}},
        "clientInfo": {"name": "harness", "version": env!("CARGO_PKG_VERSION")}
    });
    let init = tokio::time::timeout(INIT_TIMEOUT, connection.call("initialize", params))
        .await
        .map_err(|_| ApiError::AgentUnavailable("the agent did not answer initialize".into()))?
        .map_err(|e| ApiError::AgentUnavailable(format!("initialize failed: {e}")))?;
    let mut methods = parse(&init, record);
    let opencode = opencode::is_opencode(record);
    if opencode {
        methods.extend(opencode::extra_methods(record));
    }
    let views = methods.iter().map(|m| m.view.clone()).collect();
    let state = |message: String| SignInState {
        id: record.id.clone(),
        methods: views,
        message: Some(message),
        status: None,
    };
    let Some(wanted) = method else {
        if methods.is_empty() {
            return Ok(state(
                "This agent does not offer a sign-in. It uses its own config or environment variables."
                    .into(),
            ));
        }
        let status = if opencode {
            opencode::status(record, &crate::tools::with_path(&env_of(record))).await
        } else {
            None
        };
        return Ok(SignInState {
            id: record.id.clone(),
            methods: methods.into_iter().map(|m| m.view).collect(),
            message: None,
            status,
        });
    };
    let chosen = methods
        .iter()
        .find(|m| m.view.id == wanted)
        .ok_or_else(|| ApiError::NotFound(format!("sign-in method {wanted}")))?;
    if let Some((program, args, extra)) = &chosen.terminal {
        let mut env = env_of(record);
        env.extend(extra.iter().cloned());
        open_console(&record.name, program, args, &env)?;
        return Ok(state(
            "A console window opened. Finish the sign-in there, then close it.".into(),
        ));
    }
    let answer = tokio::time::timeout(
        AUTH_TIMEOUT,
        connection.call("authenticate", json!({ "methodId": wanted })),
    )
    .await;
    Ok(state(match answer {
        Ok(Ok(_)) => "Signed in.".into(),
        Ok(Err(e)) => format!("Sign-in failed: {e}"),
        Err(_) => "Sign-in timed out after 5 minutes.".into(),
    }))
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn pairs(value: Option<&Value>) -> Vec<(String, String)> {
    value
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

/// `authMethods` of an `initialize` answer. Terminal Auth comes as `type: "terminal"` (args appended to the
/// agent's own command) or as the older `_meta["terminal-auth"]` (`command`, `args`, `env`).
fn parse(init: &Value, record: &Record) -> Vec<Method> {
    let Some(list) = init.get("authMethods").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|m| {
            let id = text(m, "id")?;
            let meta = m.pointer("/_meta/terminal-auth");
            let terminal = if let Some(meta) = meta {
                let command = text(meta, "command").unwrap_or_else(|| record.program.clone());
                Some((command, strings(meta.get("args")), pairs(meta.get("env"))))
            } else if text(m, "type").as_deref() == Some("terminal") {
                let mut args = record.args.clone();
                args.extend(strings(m.get("args")));
                Some((record.program.clone(), args, pairs(m.get("env"))))
            } else {
                None
            };
            Some(Method {
                view: AuthMethod {
                    name: text(m, "name").unwrap_or_else(|| id.clone()),
                    description: text(m, "description"),
                    terminal: terminal.is_some(),
                    id,
                },
                terminal,
            })
        })
        .collect()
}

/// Characters `cmd.exe` would treat as syntax; such commands are not passed to a console.
fn shell_safe(part: &str) -> bool {
    !part
        .chars()
        .any(|c| matches!(c, '"' | '%' | '^' | '&' | '|' | '<' | '>' | '\n' | '\r'))
}

fn command_line(program: &str, args: &[String]) -> String {
    std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(" ")
}

fn open_console(
    title: &str,
    program: &str,
    args: &[String],
    env: &[(String, String)],
) -> ApiResult<()> {
    let resolved = crate::agents::resolve_program(program)
        .ok_or_else(|| ApiError::AgentUnavailable(format!("{program} was not found")))?;
    let resolved = resolved.to_string_lossy().into_owned();
    if !shell_safe(&resolved) || !args.iter().all(|a| shell_safe(a)) || !shell_safe(title) {
        return Err(ApiError::InvalidArgument(format!(
            "run this in a terminal yourself: {}",
            command_line(&resolved, args)
        )));
    }
    spawn_console(title, &resolved, args, env)
}

#[cfg(windows)]
fn spawn_console(
    title: &str,
    program: &str,
    args: &[String],
    env: &[(String, String)],
) -> ApiResult<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // cmd /K strips the outer quote pair, so the program path may contain spaces.
    let line = format!(
        "/C start \"{title} sign-in\" cmd /K \"{}\"",
        command_line(program, args)
    );
    let mut child = std::process::Command::new("cmd")
        .raw_arg(line)
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| ApiError::Internal(format!("could not open a console: {e}")))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(not(windows))]
fn spawn_console(
    _title: &str,
    program: &str,
    args: &[String],
    _env: &[(String, String)],
) -> ApiResult<()> {
    Err(ApiError::InvalidArgument(format!(
        "run this in a terminal to sign in: {}",
        command_line(program, args)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_auth_methods() {
        let mut record = super::super::tests::record("x");
        record.program = "/bin/x".into();
        record.args = vec!["--acp".into()];
        let init = json!({"authMethods": [
            {"id": "oauth", "name": "Log in with browser"},
            {"id": "term", "name": "Terminal", "type": "terminal", "args": ["login"], "env": {"A": "1"}},
            {"id": "legacy", "name": "Legacy", "_meta": {"terminal-auth": {"command": "x-login", "args": ["--now"]}}},
            {"name": "no id"}
        ]});
        let methods = parse(&init, &record);
        assert_eq!(methods.len(), 3);
        assert!(!methods[0].view.terminal);
        assert_eq!(
            methods[1].terminal,
            Some((
                "/bin/x".into(),
                vec!["--acp".into(), "login".into()],
                vec![("A".into(), "1".into())]
            ))
        );
        assert_eq!(
            methods[2].terminal.as_ref().map(|t| t.0.as_str()),
            Some("x-login")
        );
        assert!(parse(&json!({}), &record).is_empty());
    }

    #[test]
    fn console_lines_are_quoted_and_checked() {
        assert_eq!(
            command_line("C:\\a b\\x.exe", &["login".into()]),
            "\"C:\\a b\\x.exe\" \"login\""
        );
        assert!(shell_safe("C:\\a b\\x.exe"));
        assert!(!shell_safe("a&calc"));
        assert!(!shell_safe("%PATH%"));
    }
}
