//! Approval modes of the web AI apps, the API agent's own (`remote.geminiMode`): `ask` = every file change
//! and command waits for the user in Harness; `acceptEdits` = edits inside the project apply, risky commands
//! wait; `readOnly` = the write tools are hidden and refused. A waiting call never blocks (the web apps give up
//! after about 60 s): it answers NEEDS APPROVAL and the model calls again once the user allowed it. When the
//! chat open in Harness is in Machine mode nothing waits (blocked commands stay blocked).

use std::hash::{Hash, Hasher};

use serde_json::Value;

use super::files::str_arg;
use super::Gemini;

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

/// Lets the call run (`Ok`) or answers NEEDS APPROVAL. `key` identifies the exact action, `reason` is shown
/// to the user in Harness.
pub(crate) fn gate(gemini: &Gemini, key: &str, reason: &str, tool: &str) -> Result<(), String> {
    // 当前打开的聊天处于 Machine 模式（所有权限自动允许）时，网页 AI 也不再等批准，和聊天里的 agent 一致。
    if machine_on(gemini) {
        return Ok(());
    }
    match gemini.take_approval(key) {
        Some(true) => Ok(()),
        Some(false) => Err(format!(
            "NEEDS APPROVAL: still waiting for the user to approve it in Harness. Ask them, then call {tool} \
             again with exactly the same arguments."
        )),
        None => {
            gemini.ask_approval(key, reason);
            Err(format!(
                "NEEDS APPROVAL: this {reason}, so it has not happened yet. Ask the user to approve it in Harness \
                 (Settings → Remote → Web AI apps, or the phone), then call {tool} again with exactly the same \
                 arguments."
            ))
        }
    }
}

/// The chat open in Harness is in Machine mode: the hub allows every permission of its agent
/// (`harness_agent_hub::machine` gate file), so the web AI's calls in it run without asking too.
pub(crate) fn machine_on(gemini: &Gemini) -> bool {
    let (Some(chat), Some(home)) = (gemini.focus(), harness_config::harness_home()) else {
        return false;
    };
    harness_agent_hub::machine::gate_path(&home, &chat.session).is_file()
}

/// `write_file` / `edit_file` in Ask mode: the card shows the file and a short preview of the new text.
pub(crate) fn file_change(gemini: &Gemini, name: &str, args: &Value) -> Result<(), String> {
    let path = str_arg(args, "path").unwrap_or("?");
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    args.to_string().hash(&mut hasher);
    let key = format!("{name} {path} #{:06x}", hasher.finish() & 0x00ff_ffff);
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
    gate(gemini, &key, &reason, name)
}
