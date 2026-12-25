//! The tools and the prompt of a headless run (`harness-api-agent run`). Nobody can answer, approve or look at a
//! panel there, and every request carries the tool list again: four tools and a short prompt are enough.

use serde_json::{json, Value};

mod clock;
mod commit;
mod limit;
mod named;
mod output;
mod patience;
mod shell;

pub use clock::{Clock, Work};
pub use commit::Commit;
pub use limit::{cut_note, endless, LastRequest};
pub use named::{begun, last_change, missing_files};
pub use patience::Patience;
pub use shell::{name as shell_name, run as run_command, DEFAULT_SECS};

fn function(name: &str, description: &str, properties: &Value, required: &[&str]) -> Value {
    json!({"type": "function", "function": {"name": name, "description": description, "parameters": {
        "type": "object", "properties": properties, "required": required
    }}})
}

pub fn definitions() -> Vec<Value> {
    let text = json!({"type": "string"});
    let number = json!({"type": "integer"});
    vec![
        function(
            "run_command",
            &format!(
                "Run a {} command in the working directory and return its output. Stopped after {DEFAULT_SECS} s \
                 unless timeout_secs is set; jobs started with & keep running.",
                shell_name()
            ),
            &json!({"command": text, "timeout_secs": number}),
            &["command"],
        ),
        function(
            "read_file",
            "Read a text file with line numbers, or look at an image. offset and limit (lines) for a long file.",
            &json!({"path": text, "offset": number, "limit": number}),
            &["path"],
        ),
        function(
            "edit_file",
            "Replace exact strings in one file. Each old_string must occur exactly once; put all changes to the \
             file in one call. Returns the changed lines.",
            &json!({"path": text, "edits": {"type": "array", "items": {"type": "object", "properties": {
                "old_string": text, "new_string": text
            }, "required": ["old_string", "new_string"]}}}),
            &["path", "edits"],
        ),
        function(
            "write_file",
            "Create or overwrite a file.",
            &json!({"path": text, "content": text}),
            &["path", "content"],
        ),
    ]
}
