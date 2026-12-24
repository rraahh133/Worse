//! The agent's built-in coding tools and system prompt for other callers (the web AI apps served over MCP
//! by `harness-remote`): same names, schemas, output text and limits as inside the agent, so a web model
//! works the way the in-app agent does (docs/plans/web-ai-parity.md).

use std::path::Path;

use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::{command, edit, files, str_arg, truncate, Outcome, COMMAND_DEFAULT_SECS, OUTPUT_MAX};

/// The built-in tools, in the agent's order.
pub const NAMES: [&str; 6] = [
    "read_file",
    "list_dir",
    "search",
    "write_file",
    "edit_file",
    "run_command",
];

/// Tools that change files or run commands.
pub const WRITE_NAMES: [&str; 3] = ["write_file", "edit_file", "run_command"];

/// One tool definition: name, description and JSON Schema of the arguments.
pub struct Tool {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// The built-in tools for a permission mode (`readOnly` leaves out the write tools).
#[must_use]
pub fn definitions(mode: &str) -> Vec<Tool> {
    super::definitions(mode, false)
        .into_iter()
        .filter_map(|def| {
            let function = def.get("function")?;
            let name = function.get("name")?.as_str()?;
            NAMES.contains(&name).then(|| Tool {
                name: name.to_owned(),
                description: str_arg(function, "description")
                    .unwrap_or_default()
                    .to_owned(),
                parameters: function.get("parameters").cloned().unwrap_or(Value::Null),
            })
        })
        .collect()
}

/// Runs one built-in tool in `cwd`; `(ok, text)` with the agent's output format, cut at `OUTPUT_MAX`.
/// `run_command` is capped at `max_secs` (callers with a short request timeout pass less than 600).
pub async fn run(name: &str, args: &Value, cwd: &Path, max_secs: u64) -> (bool, String) {
    let token = CancellationToken::new();
    let outcome = match name {
        "read_file" => {
            files::read_file(cwd, args, |path, _, bytes| {
                Outcome::err(format!(
                    "{} is an image ({} bytes); images cannot be shown over this connection",
                    path.display(),
                    bytes.len()
                ))
            })
            .await
        }
        "list_dir" => files::list_dir(cwd, args).await,
        "search" => files::search(cwd, args, &token, true).await,
        "write_file" => files::write_file(cwd, args).await,
        "edit_file" => edit::edit_file(cwd, args).await,
        "run_command" => match str_arg(args, "command") {
            None => Outcome::err("command is required"),
            Some(command) => {
                let max = max_secs.max(1);
                let secs = args
                    .get("timeout_secs")
                    .and_then(Value::as_u64)
                    .unwrap_or(COMMAND_DEFAULT_SECS.min(max))
                    .clamp(1, max);
                command::run_shell(cwd, &token, command, secs).await
            }
        },
        other => Outcome::err(format!("unknown tool {other}")),
    };
    (outcome.ok, truncate(&outcome.text, OUTPUT_MAX))
}

/// The agent's system prompt for `cwd` (template, prompt overrides in `<HARNESS_HOME>/prompts/` and the
/// project's AGENTS.md / CLAUDE.md), with `label` as the agent name. Lines about tools the caller does not
/// have (context folding) are left out.
#[must_use]
pub fn system_prompt(label: &str, cwd: &Path, mode: &str) -> String {
    let cwd = cwd.to_string_lossy();
    let template = harness_config::prompt(harness_config::PromptId::ApiAgentSystem);
    let prompt = harness_config::render(
        &template,
        &[
            ("label", label),
            ("os", std::env::consts::OS),
            ("cwd", &cwd),
            ("shell", if cfg!(windows) { "PowerShell" } else { "sh" }),
            ("background", ""),
            ("mode", crate::session::mode_line(mode)),
            ("code_mode", ""),
        ],
    );
    let mut out: String = prompt
        .lines()
        .filter(|line| !line.contains("context_compress"))
        .collect::<Vec<_>>()
        .join("\n");
    out.push_str(&crate::project_docs::instructions(&cwd));
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use serde_json::json;

    #[test]
    fn definitions_match_the_agent() {
        let names: Vec<String> = super::definitions("acceptEdits")
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, super::NAMES);
        let read_only: Vec<String> = super::definitions("readOnly")
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(read_only, ["read_file", "list_dir", "search"]);
    }

    #[tokio::test]
    async fn tools_use_the_agent_format() {
        let dir = std::env::temp_dir().join(format!("builtin-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let (ok, text) = super::run(
            "write_file",
            &json!({"path": "a.txt", "content": "one\ntwo\n"}),
            &dir,
            45,
        )
        .await;
        assert!(ok, "{text}");
        let (ok, text) = super::run(
            "edit_file",
            &json!({"path": "a.txt", "old_string": "two", "new_string": "three"}),
            &dir,
            45,
        )
        .await;
        assert!(ok && text.contains("1 replacement"), "{text}");
        let (ok, text) = super::run("read_file", &json!({"path": "a.txt"}), &dir, 45).await;
        assert!(ok && text.contains("     2\tthree"), "{text}");
        let (ok, text) = super::run("list_dir", &json!({}), &dir, 45).await;
        assert!(ok && text.contains("a.txt"), "{text}");
        let (ok, text) = super::run("run_command", &json!({"command": "echo hi"}), &dir, 45).await;
        assert!(ok && text.starts_with("exit code: 0"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_long_file_is_read_in_parts_without_a_gap() {
        let dir = std::env::temp_dir().join(format!("builtin-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let line = format!("{}\n", "x".repeat(74));
        let text = line.repeat(900);
        std::fs::write(dir.join("long.txt"), text).unwrap();
        let (mut offset, mut seen) = (1, 0);
        for _ in 0..4 {
            let args = json!({"path": "long.txt", "offset": offset});
            let (ok, text) = super::run("read_file", &args, &dir, 45).await;
            assert!(ok && !text.contains("truncated"), "{text}");
            seen += text.lines().filter(|l| l.contains("xxx")).count();
            match text.split("use offset=").nth(1) {
                Some(next) => offset = next.trim().parse().unwrap(),
                None => break,
            }
        }
        assert_eq!(seen, 900);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prompt_names_the_caller() {
        let text =
            super::system_prompt("ChatGPT via Harness", &std::env::temp_dir(), "acceptEdits");
        assert!(text.starts_with("You are ChatGPT via Harness"), "{text}");
        assert!(!text.contains("context_compress"));
        assert!(!text.contains('{'), "unrendered placeholder: {text}");
    }
}
