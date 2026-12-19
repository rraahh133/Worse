//! JSON schemas of the MCP setup tools (`admin.rs`).

use serde_json::{json, Value};

/// Tool definitions of the setup tools.
pub(in crate::tool_gateway) fn definitions() -> Vec<Value> {
    let name = json!({"type": "string", "description": "Server name in mcp.json"});
    vec![
        json!({"name": "mcp_servers", "description": "List the user's MCP servers from mcp.json with status (running, ready, failed + error, disabled) and tool counts. Secrets are hidden.",
            "inputSchema": {"type": "object", "properties": {}}}),
        json!({"name": "mcp_templates", "description": "Ready-made MCP server entries (npx, uvx, http, filesystem, github, playwright, fetch, context7, …) to pass to mcp_add.",
            "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}}}),
        json!({"name": "mcp_add", "description": "Add or update an MCP server in the user's mcp.json, then load it and test it at once (no Harness restart, no new session). Use instead of editing mcp.json. Start from a template (values fill its <placeholders>) or give command/args or url; given fields override, others are kept. env/headers merge: null removes a key, \"***\" keeps it.",
            "inputSchema": {"type": "object", "properties": {
                "name": name, "template": {"type": "string"}, "values": {"type": "object"},
                "command": {"type": "string"}, "args": {"type": "array", "items": {"type": "string"}},
                "env": {"type": "object"}, "url": {"type": "string"}, "headers": {"type": "object"},
                "transport": {"type": "string", "enum": ["stdio", "http", "sse"]},
                "agents": {"type": "array", "items": {"type": "string"}, "description": "Only these agent ids (empty = all)"},
                "enabled": {"type": "boolean"}, "test": {"type": "boolean", "description": "Start it now and count its tools (default true)"}
            }, "required": ["name"]}}),
        json!({"name": "mcp_remove", "description": "Remove an MCP server from mcp.json and stop it.",
            "inputSchema": {"type": "object", "properties": {"name": name}, "required": ["name"]}}),
        json!({"name": "mcp_enable", "description": "Switch an MCP server on or off in mcp.json (takes effect at once).",
            "inputSchema": {"type": "object", "properties": {"name": name, "enabled": {"type": "boolean"}}, "required": ["name", "enabled"]}}),
        json!({"name": "mcp_reload", "description": "Reload mcp.json and connectors without restarting Harness: new servers become reachable through find_tools/call_tool, removed or edited ones are restarted.",
            "inputSchema": {"type": "object", "properties": {}}}),
    ]
}
