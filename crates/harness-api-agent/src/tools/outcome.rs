use serde_json::{json, Value};

use super::truncate;

/// What a tool call gives back to the model and to the client.
pub(crate) struct Outcome {
    pub text: String,
    pub ok: bool,
    /// What the client shows (ACP content blocks).
    pub content: Vec<Value>,
}

impl Outcome {
    pub fn ok(text: String) -> Self {
        Self {
            content: vec![
                json!({"type": "content", "content": {"type": "text", "text": truncate(&text, 4000)}}),
            ],
            text,
            ok: true,
        }
    }

    /// A command that ran and did not succeed: its output says why.
    pub fn failed(text: String) -> Self {
        Self {
            ok: false,
            ..Self::ok(text)
        }
    }

    pub fn err(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            content: vec![json!({"type": "content", "content": {"type": "text", "text": text}})],
            text: format!("Error: {text}"),
            ok: false,
        }
    }
}
