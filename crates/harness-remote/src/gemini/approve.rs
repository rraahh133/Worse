//! Approval modes of the web AI apps, the API agent's own (`remote.geminiMode`): `ask` = every file change
//! and command waits for the user in Harness; `acceptEdits` = edits inside the project apply, risky commands
//! wait; `readOnly` = everything that changes something ([`writes`]) is hidden and refused. A waiting call never
//! blocks (the web apps give up after about 60 s): it answers NEEDS APPROVAL and the model calls again once the
//! user allowed it. In a chat in Machine mode nothing waits (blocked commands stay blocked).

use harness_api_agent::builtin;
use serde_json::{json, Value};

use super::bound::Place;
use super::files::str_arg;
use super::{ChatFocus, Gemini};

pub(crate) const ASK: &str = "ask";
pub(crate) const ACCEPT_EDITS: &str = "acceptEdits";
pub(crate) const READ_ONLY: &str = "readOnly";

/// A stored mode, `acceptEdits` for anything unknown.
pub(crate) fn normalize(mode: &str) -> &'static str {
    match mode {
        ASK => ASK,
        READ_ONLY => READ_ONLY,
        _ => ACCEPT_EDITS,
    }
}

/// Tools besides the file and command tools that change something: a started agent edits and runs commands,
/// memory is a file every agent reads.
const OTHER_WRITES: [&str; 5] = [
    "start_agent",
    "memory_add",
    "memory_forget",
    "memory_write",
    "session_notes_write",
];

/// True when read-only mode hides and refuses `tool`.
pub(crate) fn writes(tool: &str) -> bool {
    builtin::WRITE_NAMES.contains(&tool) || OTHER_WRITES.contains(&tool)
}

/// An action the user decides on.
pub(crate) struct Action<'a> {
    pub tool: &'a str,
    /// Everything that makes it this action and no other.
    pub exact: Value,
    /// What the user reads on the card.
    pub shown: String,
    /// Reads after "this": `command pushes to a remote`.
    pub reason: String,
}

/// An approval belongs to one action in one folder: approved in project A, the same command still asks in B.
fn key(action: &Action<'_>, place: &Place) -> String {
    let root = place.root.to_string_lossy();
    super::secret::digest(&json!([action.tool, root, action.exact]).to_string())
}

/// Lets the call run (`Ok`) or answers NEEDS APPROVAL. A chat in Machine mode never waits.
pub(crate) fn gate(gemini: &Gemini, place: &Place, action: &Action<'_>) -> Result<(), String> {
    // 所在聊天处于 Machine 模式（所有权限自动允许）时，网页 AI 也不再等批准，和聊天里的 agent 一致。
    if gemini.machine_on(place.chat.as_ref()) {
        return Ok(());
    }
    confirm(gemini, place, action)
}

/// As [`gate`], also in Machine mode.
pub(crate) fn confirm(gemini: &Gemini, place: &Place, action: &Action<'_>) -> Result<(), String> {
    let Action {
        tool,
        shown,
        reason,
        ..
    } = action;
    let key = key(action, place);
    match gemini.take_approval(&key) {
        Some(true) => Ok(()),
        Some(false) => Err(format!(
            "NEEDS APPROVAL: still waiting for the user to approve it in Harness. Ask them, then call {tool} \
             again with exactly the same arguments."
        )),
        None => {
            let folder = place.root.display();
            gemini.ask_approval(&key, shown, &format!("{reason} (in {folder})"));
            Err(format!(
                "NEEDS APPROVAL: this {reason}, so it has not happened yet. Ask the user to approve it in Harness \
                 (Settings → Remote → Web AI apps, or the phone), then call {tool} again with exactly the same \
                 arguments."
            ))
        }
    }
}

impl Gemini {
    /// `chat` is in Machine mode: the hub allows every permission of its agent (`harness_agent_hub::machine`
    /// gate file), so the web AI's calls in it run without asking too.
    pub(crate) fn machine_on(&self, chat: Option<&ChatFocus>) -> bool {
        chat.is_some_and(|chat| self.machine_chat(&chat.session))
    }

    pub(crate) fn machine_chat(&self, session: &str) -> bool {
        harness_agent_hub::machine::gate_path(&self.home, session).is_file()
    }
}

/// `write_file` / `edit_file` in Ask mode: the card shows the file and a short preview of the new text.
pub(crate) fn file_change(
    gemini: &Gemini,
    place: &Place,
    name: &str,
    args: &Value,
) -> Result<(), String> {
    let path = str_arg(args, "path").unwrap_or("?");
    let new = str_arg(args, "new_string")
        .or_else(|| str_arg(args, "content"))
        .unwrap_or_default();
    let preview: String = new.chars().take(160).collect();
    let more = if new.chars().count() > 160 {
        " …"
    } else {
        ""
    };
    let reason = if name == "edit_file" {
        format!("edit changes {path} to: {preview}{more}")
    } else {
        format!("write replaces {path} with: {preview}{more}")
    };
    let mut exact = args.clone();
    if let Some(args) = exact.as_object_mut() {
        args.remove("why");
    }
    let action = Action {
        tool: name,
        exact,
        shown: format!("{name} {path}"),
        reason,
    };
    gate(gemini, place, &action)
}
