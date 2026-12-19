//! Ready-made `mcp.json` entries for `mcp_add`, so an agent fills two or three `<placeholders>` instead of
//! reading the overlay file and guessing its format. `<name>` parts are filled from `values`.

use harness_agent_config::McpServer;
use serde_json::{json, Value};

fn all() -> Value {
    json!([
        {"id": "npx", "description": "Any MCP server published on npm (stdio). Fill <package>.",
         "server": {"transport": "stdio", "command": "npx", "args": ["-y", "<package>"]}},
        {"id": "uvx", "description": "Any Python MCP server on PyPI (stdio, needs uv). Fill <package>.",
         "server": {"transport": "stdio", "command": "uvx", "args": ["<package>"]}},
        {"id": "command", "description": "A local executable that speaks MCP on stdio. Fill <command>; add args/env.",
         "server": {"transport": "stdio", "command": "<command>"}},
        {"id": "http", "description": "Remote Streamable HTTP server. Fill <url> and <token> (or pass headers: {\"Authorization\": null} when it needs no key).",
         "server": {"transport": "http", "url": "<url>", "headers": {"Authorization": "Bearer <token>"}}},
        {"id": "filesystem", "description": "Read and write files under one folder. Fill <folder>.",
         "server": {"transport": "stdio", "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "<folder>"]}},
        {"id": "github", "description": "GitHub's remote MCP server (repos, issues, pull requests). Fill <token> with a personal access token.",
         "server": {"transport": "http", "url": "https://api.githubcopilot.com/mcp/", "headers": {"Authorization": "Bearer <token>"}}},
        {"id": "playwright", "description": "Browser automation with Playwright.",
         "server": {"transport": "stdio", "command": "npx", "args": ["-y", "@playwright/mcp@latest"]}},
        {"id": "fetch", "description": "Fetch a URL and return it as markdown (needs uv).",
         "server": {"transport": "stdio", "command": "uvx", "args": ["mcp-server-fetch"]}},
        {"id": "context7", "description": "Up-to-date library documentation (remote).",
         "server": {"transport": "http", "url": "https://mcp.context7.com/mcp"}},
        {"id": "sequential-thinking", "description": "Step-by-step thinking scratchpad.",
         "server": {"transport": "stdio", "command": "npx", "args": ["-y", "@modelcontextprotocol/server-sequential-thinking"]}},
        {"id": "sqlite", "description": "Query a SQLite database file (needs uv). Fill <db_path>.",
         "server": {"transport": "stdio", "command": "uvx", "args": ["mcp-server-sqlite", "--db-path", "<db_path>"]}}
    ])
}

/// Templates whose id or description contains `query` (all when empty).
pub(super) fn list(query: &str) -> Value {
    let query = query.trim().to_lowercase();
    let Value::Array(items) = all() else {
        return json!([]);
    };
    let hits: Vec<Value> = items
        .into_iter()
        .filter(|t| query.is_empty() || t.to_string().to_lowercase().contains(&query))
        .collect();
    json!({"templates": hits, "usage": "mcp_add {name, template, values: {placeholder: value}} — values fill the <placeholder> parts; then the server is saved, loaded and tested."})
}

/// The server of template `id`.
pub(super) fn server(id: &str) -> Result<McpServer, String> {
    let Value::Array(items) = all() else {
        return Err("no templates".into());
    };
    let template = items
        .into_iter()
        .find(|t| t["id"] == id)
        .ok_or_else(|| format!("unknown template {id}; see mcp_templates"))?;
    serde_json::from_value(template["server"].clone()).map_err(|e| e.to_string())
}

/// Replaces every `<key>` of `values` in the strings of `server`.
pub(super) fn fill(server: &mut McpServer, values: &serde_json::Map<String, Value>) {
    let apply = |text: &mut String| {
        for (key, value) in values {
            if let Some(value) = value.as_str() {
                *text = text.replace(&format!("<{key}>"), value);
            }
        }
    };
    for text in server
        .command
        .iter_mut()
        .chain(server.url.iter_mut())
        .chain(server.args.iter_mut())
        .chain(server.env.values_mut())
        .chain(server.headers.values_mut())
    {
        apply(text);
    }
}

/// `<placeholder>` parts still left in `server`.
pub(super) fn unfilled(server: &McpServer) -> Vec<String> {
    let mut out = Vec::new();
    let texts = server
        .command
        .iter()
        .chain(server.url.iter())
        .chain(server.args.iter())
        .chain(server.env.values())
        .chain(server.headers.values());
    for text in texts {
        let mut rest = text.as_str();
        while let Some(start) = rest.find('<') {
            let tail = &rest[start + 1..];
            let Some(end) = tail.find('>') else { break };
            let key = &tail[..end];
            if !key.is_empty()
                && key
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
            {
                out.push(key.to_owned());
            }
            rest = &tail[end + 1..];
        }
    }
    out.sort();
    out.dedup();
    out
}
