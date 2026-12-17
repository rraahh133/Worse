//! Memory and session-notes tools of the web AI apps: the `harness-memory` MCP server's own tools
//! (`harness_agent_hub::mcp`), so a web model keeps project memory and the open chat's working notes the way
//! the in-app agents do.

use std::path::Path;

use harness_agent_hub::memory::MemoryFiles;
use serde_json::{json, Value};

/// Name memories written from the web are attributed to.
const AGENT: &str = "Web AI app";

/// Tools that only read.
const READS: [&str; 5] = [
    "memory_read",
    "memory_search",
    "memory_recent",
    "memory_session",
    "session_notes_read",
];

/// The memory tools as `(name, description, schema, read_only)`.
pub(crate) fn definitions() -> Vec<(String, String, Value, bool)> {
    let list = harness_agent_hub::mcp::tool_list();
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let name = t.get("name")?.as_str()?.to_owned();
            let description = t
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let schema = t
                .get("inputSchema")
                .cloned()
                .unwrap_or_else(|| json!({"type": "object"}));
            let read = READS.contains(&name.as_str());
            Some((name, description, schema, read))
        })
        .collect()
}

/// True for a memory tool name.
pub(crate) fn handles(name: &str) -> bool {
    name.starts_with("memory_") || name.starts_with("session_notes_")
}

/// Runs one memory tool for `root`; session notes belong to the chat open in Harness (`session`).
pub(crate) async fn call(
    root: &Path,
    session: Option<String>,
    name: &str,
    args: &Value,
) -> Result<String, String> {
    let home = harness_config::harness_home().ok_or("Harness data folder not found")?;
    let (root, name, args) = (root.to_path_buf(), name.to_owned(), args.clone());
    let result = tokio::task::spawn_blocking(move || {
        let memory = MemoryFiles::new(home.as_path());
        harness_agent_hub::mcp::call_tool(
            &memory,
            &home,
            Some(&root),
            session.as_deref(),
            Some(AGENT),
            &json!({"name": name, "arguments": args}),
        )
    })
    .await
    .map_err(|e| e.to_string())?;
    let text = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        Err(text)
    } else {
        Ok(text)
    }
}
