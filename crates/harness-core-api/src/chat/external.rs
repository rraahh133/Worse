//! Live tool calls of a web AI app (`ChatGPT`, `Gemini`) working through Harness (API 0.34.0): shown in the chat
//! open in Harness as a running turn, kept in its transcript and the next agent's catch-up like a normal turn.

use serde::{Deserialize, Serialize};

use crate::types::{SessionId, ToolCallView};

/// One tool call of a web AI app, sent when it starts (in progress) and again when it ends (same id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalToolCall {
    pub session_id: SessionId,
    /// Who made the call, e.g. `ChatGPT`.
    pub source: String,
    /// `None`: the web app went quiet, the running turn ends.
    pub tool: Option<ToolCallView>,
}
