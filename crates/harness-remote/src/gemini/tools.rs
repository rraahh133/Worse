//! Tool list and dispatch of the Gemini Web app.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use harness_api_agent::builtin;
use harness_core_api::{ExternalSay, HarnessCore, SessionId};
use serde_json::{json, Value};

use super::files::str_arg;
use super::guard::{classify, Verdict};
use super::{agents, approve, command, files, jobs, memory, record, session, Gemini};

const READ_ONLY: &str = "read";
const WRITES: &str = "write";
const OPEN_WORLD: &str = "open";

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

/// Name the web model goes by in the shared system prompt.
const LABEL: &str = "a web AI assistant connected through Harness";

/// Adds the optional `why` argument: shown live in Harness as the model's reasoning before the call.
fn with_why(mut schema: Value) -> Value {
    if let Some(props) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.insert(
            "why".into(),
            json!({"type": "string", "description": "One short sentence: what you are doing and why. Shown live to the user in Harness."}),
        );
    }
    schema
}

/// The API agent's built-in tools as MCP entries (same names, descriptions and schemas, plus `why`).
fn builtin_tools(mode: &str) -> Vec<Value> {
    builtin::definitions(mode)
        .into_iter()
        .map(|mut t| {
            t.parameters = with_why(t.parameters);
            if t.name == "run_command" {
                let description = format!(
                    "{} Over this connection the call answers after {} s with a command id when the command is still running; then call command_output with that id. Risky commands answer NEEDS APPROVAL until the user approves them in Harness; then call again with the same command.",
                    t.description,
                    jobs::WAIT_SECS
                );
                tool(&t.name, &description, OPEN_WORLD, &t.parameters)
            } else {
                let kind = if builtin::WRITE_NAMES.contains(&t.name.as_str()) { WRITES } else { READ_ONLY };
                tool(&t.name, &t.description, kind, &t.parameters)
            }
        })
        .collect()
}

/// MCP `tools/list` entries.
pub(crate) fn definitions(mode: &str) -> Vec<Value> {
    let mut out = vec![tool(
        "get_context",
        "Access to the user's own computer through Harness. Call this first whenever the user asks about \
         their files, folder, project, code or terminal: returns your working instructions (the same ones \
         Harness's own coding agent follows), the project folder, its rules (AGENTS.md / CLAUDE.md), how \
         approvals work and the top of the project tree.",
        READ_ONLY,
        &json!({"type": "object", "properties": {}}),
    )];
    out.push(tool(
        "harness_say",
        "Mirror your conversation into the Harness chat the user has open, so it reads like a normal chat there. kind=prompt with the user's message verbatim at the start of every new message; kind=thought for your reasoning while you work; kind=answer with your full reply (the same text you show the user) at the end. Shown only; it changes nothing.",
        READ_ONLY,
        &json!({"type": "object", "properties": {
            "kind": {"type": "string", "enum": ["prompt", "thought", "answer"]},
            "text": {"type": "string", "description": "The message, reasoning or reply (Markdown)"}},
            "required": ["kind", "text"]}),
    ));
    out.extend(builtin_tools(mode));
    out.extend(
        memory::definitions()
            .into_iter()
            .map(|(name, description, schema, read)| {
                tool(
                    &name,
                    &description,
                    if read { READ_ONLY } else { WRITES },
                    &schema,
                )
            }),
    );
    out.extend([
        tool("list_agents", "The user's coding agents in Harness (Claude Code, Codex, …) and whether they are \
              available.", READ_ONLY, &json!({"type": "object", "properties": {}})),
        tool("start_agent", "Hand a task to one of the user's Harness agents. It works in the project in the \
              background; the user watches it in Harness. Returns a session id for agent_result.", OPEN_WORLD,
              &json!({"type": "object", "properties": {
                  "prompt": {"type": "string", "description": "Complete task description"},
                  "agent": {"type": "string", "description": "Agent id from list_agents; default the user's first"},
                  "session_id": {"type": "string", "description": "Continue this earlier session instead"}},
                  "required": ["prompt"]})),
        tool("read_session", "Transcript of a Harness chat: by default the chat the user has open in Harness right now (its prompts, the agent's answers, tool calls and plan), so you can continue that work. Call it when the user refers to \"this chat\", \"the session\", earlier work or what the agent did.",
              READ_ONLY, &json!({"type": "object", "properties": {
                  "session_id": {"type": "string", "description": "Another chat of this project (from list_sessions); default the open chat"},
                  "turns": {"type": "integer", "description": "Newest turns to return, 1-50 (default 10)"}}})),
        tool("list_sessions", "Recent Harness chats in this project, newest first; the one open in Harness is marked.", READ_ONLY, &json!({"type": "object", "properties": {
                  "query": {"type": "string", "description": "Only chats whose title or text contains this"}}})),
        tool("command_output", "Wait for the rest of a run_command that answered \"still running\" (up to 40 s more per call); returns the agent's normal command result once it ends.", READ_ONLY,
              &json!({"type": "object", "properties": {"id": {"type": "string", "description": "Command id from run_command"}},
                  "required": ["id"]})),
        tool("agent_result", "Status and latest answer of a session started with start_agent.", READ_ONLY,
              &json!({"type": "object", "properties": {"session_id": {"type": "string"}},
                  "required": ["session_id"]})),
    ]);
    out
}

/// Notes that only apply over the web connection, appended to the shared system prompt.
fn web_notes(root: &Path) -> String {
    format!(
        "\n\n# Working through Harness from a web chat\n\
         - You have real access to the project folder on the user's computer through these tools; never say you \
         cannot reach their files or terminal. Files outside {} are off limits.\n\
         - Risky commands (push, network, installs, deletes, paths outside the project) answer NEEDS APPROVAL: ask \
         the user to approve it in Harness (Settings → Remote → Web AI apps, or the phone), then call run_command \
         again with exactly the same command.\n\
         - run_command answers after {} s with a command id when the command is still running; command_output \
         waits for the rest. Servers and watchers that never end belong to start_agent.\n\
         - Explore with list_dir, search and read_file before you answer, and name the files you looked at. \
         The project folder is the working directory: list_dir with no path (or \".\") lists it, and paths are \
         relative to it (src/main.rs).\n\
         - When a tool fails, tell the user its exact error text; never guess what a folder or file is.\n\
         - Harness memory is shared with the user's other agents: memory_search before asking the user to repeat \
         something, memory_add for durable facts. session_notes_read / session_notes_write are the working notes \
         of the chat open in Harness; keep them current while you work there.\n\n\
         Top of the project:\n{}",
        root.display(),
        jobs::WAIT_SECS,
        files::list_directory(root, &json!({"depth": 2})).unwrap_or_default()
    )
}

/// The full working instructions: the API agent's system prompt plus the web notes.
pub(crate) fn instructions(
    root: &Path,
    chat: Option<&super::ChatFocus>,
    mode: &str,
    machine: bool,
) -> String {
    let mut text = builtin::system_prompt(LABEL, root, mode);
    text.push_str(&web_notes(root));
    if let Some(chat) = chat {
        let _ = write!(
            text,
            "\n\nThe user has the Harness chat \"{}\" (session {}) open; this folder is its project. Call \
             read_session to see what was asked and done there and continue that work; start_agent with this \
             session_id hands the next step to the chat's own agent.\n\n\
             # Mirror the conversation into that chat\n\
             The user watches your work live in Harness, like a normal agent turn. For every new user message: \
             first harness_say(kind=\"prompt\", text=<their message, verbatim>); give each tool call a short \
             `why`; share real reasoning with harness_say(kind=\"thought\") when you plan or change course; and \
             end with harness_say(kind=\"answer\", text=<your full reply, the same Markdown you show the \
             user>). Do this every turn, also when you use no other tool.",
            chat.title, chat.session
        );
        if machine {
            text.push_str(
                " The chat is in Machine mode: commands and file changes run without asking the user; do not ask for confirmation, just do the work.",
            );
        }
    }
    text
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
    match classify(cmd, command::names_outside(root, cmd)) {
        Verdict::Blocked(reason) => {
            return Err(format!("BLOCKED: {reason}. This command will not run."))
        }
        // Machine 模式：用户允许一切，危险命令也照常运行（读取密钥的命令仍然拦截）。
        Verdict::Dangerous(_) if approve::machine_on(gemini) => {}
        Verdict::Dangerous(reason) => {
            return Err(format!(
                "BLOCKED: {reason} (it runs only when the chat open in Harness is in Machine mode)."
            ))
        }
        Verdict::Confirm(reason) => {
            approve::gate(gemini, cmd, &format!("command {reason}"), "run_command")?;
        }
        // Ask 模式：和 API agent 一样，每条命令都要用户批准。
        Verdict::Run if gemini.mode() == approve::ASK => {
            approve::gate(gemini, cmd, "command runs in Ask mode", "run_command")?;
        }
        Verdict::Run => {}
    }
    let (ok, text) = jobs::run(root.to_path_buf(), args).await;
    if ok {
        Ok(text)
    } else {
        Err(text)
    }
}

/// A built-in file tool, after checking that its path stays inside the project.
async fn file_tool(root: &Path, name: &str, args: &Value) -> Result<String, String> {
    let path = str_arg(args, "path").unwrap_or(".");
    let path = files::inside(root, path)?;
    let mut args = args.clone();
    args["path"] = json!(path.to_string_lossy());
    match builtin::run(name, &args, root, 0).await {
        (true, text) => Ok(text),
        (false, text) => Err(text),
    }
}

/// Runs one tool; `(ok, text)`. With a chat open in Harness the call shows there live.
pub(crate) async fn call(
    gemini: &Gemini,
    core: &Arc<dyn HarnessCore>,
    app: &str,
    name: &str,
    args: &Value,
) -> (bool, String) {
    let Some(root) = gemini.project() else {
        return (false, "No project is chosen. Ask the user to pick one in Harness: Settings → Remote → Web AI apps.".into());
    };
    let chat = gemini.focus().map(|f| SessionId::new(f.session));
    if name == "harness_say" {
        return say(core, chat, app, args).await;
    }
    let id = record::new_id();
    if let Some(session) = &chat {
        let view = record::view(&root, &id, name, title(name, args), args, None);
        let why = str_arg(args, "why");
        record::started(core.as_ref(), session.clone(), app, why, view).await;
    }
    let (ok, text) = match dispatch(gemini, core.as_ref(), &root, name, args).await {
        Ok(text) => (true, text),
        Err(text) => (false, text),
    };
    gemini.record(name, title(name, args), ok);
    if let Some(session) = chat {
        let view = record::view(&root, &id, name, title(name, args), args, Some((ok, &text)));
        record::finished(core, session, app, view).await;
    }
    (ok, text)
}

/// `harness_say`: the prompt, a thought or the answer into the open chat.
async fn say(
    core: &Arc<dyn HarnessCore>,
    chat: Option<SessionId>,
    app: &str,
    args: &Value,
) -> (bool, String) {
    let text = str_arg(args, "text").unwrap_or_default().to_owned();
    let said = match str_arg(args, "kind") {
        Some("prompt") => ExternalSay::Prompt(text),
        Some("thought") => ExternalSay::Thought(text),
        Some("answer") => ExternalSay::Answer(text),
        _ => return (false, "kind must be prompt, thought or answer".into()),
    };
    let Some(session) = chat else {
        return (true, "not shown: no chat is open in Harness".into());
    };
    record::say(core, session, app, said).await;
    (true, "shown in Harness".into())
}

async fn dispatch(
    gemini: &Gemini,
    core: &dyn HarnessCore,
    root: &Path,
    name: &str,
    args: &Value,
) -> Result<String, String> {
    match name {
        "get_context" => Ok(instructions(
            root,
            gemini.focus().as_ref(),
            gemini.mode(),
            approve::machine_on(gemini),
        )),
        "run_command" => run_command(gemini, root, args).await,
        "command_output" => jobs::output(args).await,
        _ if gemini.mode() == approve::READ_ONLY && builtin::WRITE_NAMES.contains(&name) => {
            Err("refused: Web AI apps are in read-only mode in Harness".into())
        }
        "read_file" | "list_dir" | "search" => file_tool(root, name, args).await,
        "write_file" | "edit_file" => {
            if gemini.mode() == approve::ASK {
                approve::file_change(gemini, name, args)?;
            }
            file_tool(root, name, args).await
        }
        "list_agents" => agents::list(core).await,
        "start_agent" => agents::start(core, root, args).await,
        "agent_result" => agents::result(core, root, args).await,
        "read_session" => session::read(gemini, core, root, args).await,
        "list_sessions" => session::list(gemini, core, root, args).await,
        other if memory::handles(other) => {
            memory::call(root, gemini.focus().map(|f| f.session), other, args).await
        }
        other => Err(format!("unknown tool {other}")),
    }
}
