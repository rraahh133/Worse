//! Tool calls a web AI app (`ChatGPT`, `Gemini`) made through Harness (API 0.34.0): recorded in the chat open in
//! Harness, so the transcript, Turn changes and the next agent's catch-up see them like a normal turn.

use serde::{Deserialize, Serialize};

use crate::types::{SessionId, ToolCallView};

/// One finished tool call of a web AI app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalToolCall {
    pub session_id: SessionId,
    /// Who made the call, e.g. `ChatGPT`.
    pub source: String,
    pub tool: ToolCallView,
}
