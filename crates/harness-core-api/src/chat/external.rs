//! Live work of a web AI app (`ChatGPT`, `Gemini`) through Harness (API 0.34.0): shown in the chat open in
//! Harness as a running turn (the user's prompt, reasoning, tool calls, answer), kept in its transcript and the
//! next agent's catch-up like a normal turn.

use serde::{Deserialize, Serialize};

use crate::types::{SessionId, ToolCallView};

/// One update from a web AI app. A tool call is sent when it starts (in progress) and again when it ends (same
/// id). With neither `tool` nor `say` the web app went quiet and the running turn ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalToolCall {
    pub session_id: SessionId,
    /// Who made the call, e.g. `ChatGPT`.
    pub source: String,
    pub tool: Option<ToolCallView>,
    /// What the web model reported about its work (its `harness_say` tool).
    #[serde(default)]
    pub say: Option<ExternalSay>,
}

/// Text a web model reports, shown like an agent's own stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "text", rename_all = "camelCase")]
pub enum ExternalSay {
    /// The user's message in the web app: starts a new turn with it as the user bubble.
    Prompt(String),
    /// Reasoning, shown as a thought block.
    Thought(String),
    /// Reply text, shown as the turn's answer.
    Answer(String),
}
