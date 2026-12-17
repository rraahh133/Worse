//! Tool list and dispatch of the Gemini Web app.

use std::fmt::Write as _;
use std::path::Path;

use harness_core_api::HarnessCore;
use serde_json::{json, Value};

use super::files::str_arg;
use super::guard::{classify, Verdict};
use super::{agents, command, files, Gemini};

const READ_ONLY: &str = "read";
const WRITES: &str = "write";
const OPEN_WORLD: &str = "open";
const DOCS_MAX: usize = 4000;

fn tool(name: &str, description: &str, kind: &str, schema: &Value) -> Value {
    // Gemini 把缺少 destructiveHint 的工具标成 "Destructive"，所以只读工具必须显式写 false。
    let annotations = match kind {
        READ_ONLY => {
            json!({"readOnlyHint": true, "destructiveHint": false, "openWorldHint": false})
        }
        WRITES => json!({"readOnlyHint": false, "destructiveHint": true, "openWorldHint": false}),
        _ => json!({"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true}),
    };
    json!({"name": name, "description": description, "inputSchema": schema, "annotations": annotations})
}

fn path_prop() -> Value {
    json!({"type": "string", "description": "Path relative to the project folder (or absolute inside it)"})
}

/// MCP `tools/list` entries.
pub(crate) fn definitions() -> Vec<Value> {
    vec![
        tool("get_context", "Access to the user's own computer through Harness. Call this first whenever the \
              user asks about their files, folder, project, code or terminal: returns the current project folder \
              on their computer, operating system and shell, the project's rules (AGENTS.md / GEMINI.md / \
              CLAUDE.md) and how approvals work.", READ_ONLY,
              &json!({"type": "object", "properties": {}})),
        tool("read_file", "Read a text file; returns numbered lines. offset/limit for large files.", READ_ONLY,
              &json!({"type": "object", "properties": {"path": path_prop(),
                  "offset": {"type": "integer", "description": "First line (1-based)"},
                  "limit": {"type": "integer", "description": "Number of lines, default 2000"}}, "required": ["path"]})),
        tool("list_directory", "List a folder as a tree of relative paths (folders end with /). depth 1-4, \
              default 2; .git, node_modules, target and build output are not opened.", READ_ONLY,
              &json!({"type": "object", "properties": {"path": path_prop(),
                  "depth": {"type": "integer", "description": "Levels to list, 1-4 (default 2)"}}})),
        tool("search", "Search file contents (regular expression, case-insensitive by default, skips .gitignore'd \
              files). Returns path:line: text.", READ_ONLY,
              &json!({"type": "object", "properties": {
                  "pattern": {"type": "string"},
                  "path": path_prop(),
                  "regex": {"type": "boolean", "description": "false = literal text"},
                  "case_sensitive": {"type": "boolean"}}, "required": ["pattern"]})),
        tool("write_file", "Create or overwrite a file.", WRITES,
              &json!({"type": "object", "properties": {"path": path_prop(), "content": {"type": "string"}},
                  "required": ["path", "content"]})),
        tool("edit_file", "Replace an exact string in a file (must match once unless replace_all). Read first.",
              WRITES, &json!({"type": "object", "properties": {"path": path_prop(),
                  "old_string": {"type": "string"}, "new_string": {"type": "string"},
                  "replace_all": {"type": "boolean"}}, "required": ["path", "old_string", "new_string"]})),
        tool("run_command", &format!("Run one {} command in the project folder; returns the exit code and output. \
              At most {} s: long builds, servers and test suites belong to start_agent. Risky commands answer \
              NEEDS APPROVAL until the user approves them in Harness; then call again with the same command.",
              if cfg!(windows) { "PowerShell" } else { "sh" }, command::MAX_SECS), OPEN_WORLD,
              &json!({"type": "object", "properties": {"command": {"type": "string"},
                  "timeout_seconds": {"type": "integer", "description": "Default 30, at most 45"}},
                  "required": ["command"]})),
        tool("list_agents", "The user's coding agents in Harness (Claude Code, Codex, …) and whether they are \
              available.", READ_ONLY, &json!({"type": "object", "properties": {}})),
        tool("start_agent", "Hand a task to one of the user's Harness agents. It works in the project in the \
              background; the user watches it in Harness. Returns a session id for agent_result.", OPEN_WORLD,
              &json!({"type": "object", "properties": {
                  "prompt": {"type": "string", "description": "Complete task description"},
                  "agent": {"type": "string", "description": "Agent id from list_agents; default the user's first"},
                  "session_id": {"type": "string", "description": "Continue this earlier session instead"}},
                  "required": ["prompt"]})),
        tool("agent_result", "Status and latest answer of a session started with start_agent.", READ_ONLY,
              &json!({"type": "object", "properties": {"session_id": {"type": "string"}},
                  "required": ["session_id"]})),
    ]
}

fn context(root: &Path) -> String {
    let mut docs = String::new();
    for name in ["AGENTS.md", "GEMINI.md", "CLAUDE.md"] {
        if let Ok(text) = std::fs::read_to_string(root.join(name)) {
            let _ = writeln!(docs, "--- {name} ---\n{}", text.trim());
        }
    }
    let docs: String = docs.chars().take(DOCS_MAX).collect();
    format!(
        "Project folder: {}\nOperating system: {}; run_command uses {}.\nYou work through Harness, the user's \
         desktop agent app. Files outside the project folder are off limits. Risky commands (push, network, \
         installs, deletes, paths outside the project) answer NEEDS APPROVAL: tell the user to approve it in \
         Harness (Settings → Remote → Web AI apps, or the phone), then call run_command again with the same \
         command. Long work goes to start_agent. Explore the project with list_directory, search and read_file \
         before you answer, and explain what you found in detail.\n\nTop level of the project:\n{}\n\n{}",
        root.display(),
        std::env::consts::OS,
        if cfg!(windows) { "PowerShell" } else { "sh" },
        files::list_directory(root, &json!({"depth": 1})).unwrap_or_default(),
        if docs.is_empty() { "(no AGENTS.md / GEMINI.md / CLAUDE.md)".to_owned() } else { docs }
    )
}

fn title(name: &str, args: &Value) -> String {
    let arg = ["path", "pattern", "command", "prompt", "session_id"]
        .iter()
        .find_map(|k| str_arg(args, k))
        .unwrap_or("");
    let arg: String = arg.chars().take(120).collect();
    if arg.is_empty() {
        name.to_owned()
    } else {
        format!("{name} {arg}")
    }
}

async fn run_command(gemini: &Gemini, root: &Path, args: &Value) -> Result<String, String> {
    let cmd = str_arg(args, "command")
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .ok_or("command is required")?;
    let secs = args
        .get("timeout_seconds")
        .and_then(Value::as_u64)
        .unwrap_or(command::DEFAULT_SECS);
    match classify(cmd, command::names_outside(root, cmd)) {
        Verdict::Blocked(reason) => return Err(format!("BLOCKED: {reason}. This command will not run.")),
        Verdict::Confirm(reason) => match gemini.take_approval(cmd) {
            Some(true) => {}
            Some(false) => {
                return Err("NEEDS APPROVAL: still waiting for the user to approve it in Harness. Ask them, then \
                            call run_command again with the same command."
                    .into())
            }
            None => {
                gemini.ask_approval(cmd, reason);
                return Err(format!(
                    "NEEDS APPROVAL: this command {reason}, so it has not run. Ask the user to approve it in \
                     Harness (Settings → Remote → Web AI apps, or the phone), then call run_command again with \
                     exactly the same command."
                ));
            }
        },
        Verdict::Run => {}
    }
    let (ok, text) = command::run(root, cmd, secs).await;
    if ok {
        Ok(text)
    } else {
        Err(text)
    }
}

/// Runs one tool; `(ok, text)`.
pub(crate) async fn call(
    gemini: &Gemini,
    core: &dyn HarnessCore,
    name: &str,
    args: &Value,
) -> (bool, String) {
    let Some(root) = gemini.project() else {
        return (false, "No project is chosen. Ask the user to pick one in Harness: Settings → Remote → Web AI apps.".into());
    };
    let blocking = |f: fn(&Path, &Value) -> Result<String, String>| {
        let (root, args) = (root.clone(), args.clone());
        async move {
            tokio::task::spawn_blocking(move || f(&root, &args))
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        }
    };
    let result = match name {
        "get_context" => Ok(context(&root)),
        "read_file" => blocking(files::read_file).await,
        "list_directory" => blocking(files::list_directory).await,
        "search" => blocking(files::search).await,
        "write_file" => blocking(files::write_file).await,
        "edit_file" => blocking(files::edit_file).await,
        "run_command" => run_command(gemini, &root, args).await,
        "list_agents" => agents::list(core).await,
        "start_agent" => agents::start(core, &root, args).await,
        "agent_result" => agents::result(core, &root, args).await,
        other => Err(format!("unknown tool {other}")),
    };
    let ok = result.is_ok();
    gemini.record(name, title(name, args), ok);
    match result {
        Ok(text) => (true, text),
        Err(text) => (false, text),
    }
}
