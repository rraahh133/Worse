//! How agents reach the project's graph: the `graphify` MCP server, started on demand by the `harness-tools`
//! gateway rather than attached to every session.

use std::path::Path;

use serde_json::{json, Value};

use super::{mcp_cli, paths, MCP_NAME};

/// ACP `McpServer` (stdio) entry of the project's graph: only when the graph exists and `graphify-mcp` is
/// installed.
#[must_use]
pub fn mcp_server(workspace: &str) -> Option<Value> {
    let graph = paths(Path::new(workspace)).graph;
    if !graph.is_file() {
        return None;
    }
    let program = mcp_cli()?;
    Some(json!({
        "name": MCP_NAME,
        "command": program.to_string_lossy(),
        "args": [graph.to_string_lossy()],
        "env": []
    }))
}

/// Env var naming the `graph.json` the `harness-tools` gateway fronts as the `graphify` server.
pub const GATEWAY_GRAPH_ENV: &str = "HARNESS_GATEWAY_GRAPH";

/// Hands the project's graph to the `harness-tools` gateway entry in `servers` (when the graph exists and
/// `graphify-mcp` is installed), so its Python server starts only when a graph tool is called.
// 修复：graphify-mcp 直接挂在每个会话上，一启动就把整个 graph.json 读进几百 MB 的 Python，没人用也一直占着；
// 现在经网关按需启动，闲置后由网关停掉。
pub fn attach_to_gateway(servers: &mut [Value], workspace: &str) {
    let graph = paths(Path::new(workspace)).graph;
    if !graph.is_file() || mcp_cli().is_none() {
        return;
    }
    let gateway = harness_agent_config::overlay::GATEWAY_SERVER;
    let env = servers
        .iter_mut()
        .find(|s| s.get("name").and_then(Value::as_str) == Some(gateway))
        .and_then(|s| s.get_mut("env"))
        .and_then(Value::as_array_mut);
    if let Some(env) = env {
        env.push(json!({"name": GATEWAY_GRAPH_ENV, "value": graph.to_string_lossy()}));
    }
}

/// The `graphify` server the gateway fronts, from [`GATEWAY_GRAPH_ENV`] (gateway process side).
#[must_use]
pub fn gateway_server() -> Option<harness_agent_config::McpServer> {
    let graph = std::env::var(GATEWAY_GRAPH_ENV)
        .ok()
        .filter(|g| !g.is_empty())?;
    let program = mcp_cli()?;
    Some(harness_agent_config::McpServer {
        name: MCP_NAME.to_owned(),
        command: Some(program.to_string_lossy().into_owned()),
        args: vec![graph],
        enabled: Some(true),
        ..Default::default()
    })
}
