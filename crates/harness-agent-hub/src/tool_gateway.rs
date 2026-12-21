//! `harness-tools`: one MCP server that fronts the user's overlay servers (`mcp.json`) for agents that break
//! or drop tools when they get hundreds of them (agy, the API agent). The agent sees two tools, `find_tools`
//! and `call_tool`; the real servers start on first use, inside this process tree. Their tool lists are cached
//! on disk, so `find_tools` starts a server only the first time it is seen (or after its command changed).
//!
//! The gateway reads `mcp.json` itself (`HARNESS_HOME`, `HARNESS_GATEWAY_AGENT`), so no server env or key
//! passes through the agent's `session/new`. It also carries the MCP setup tools (`admin.rs`: list, templates,
//! add, remove, enable, reload), and re-reads `mcp.json` when it changes, so no restart is needed.

mod admin;
mod cache;
mod templates;
mod upstream;

pub use admin::load_servers;

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use harness_agent_config::{McpServer, McpTransport};
use serde_json::{json, Value};

use cache::ToolCache;
use upstream::Upstream;

/// Most matches `find_tools` returns.
const MAX_MATCHES: usize = 25;
const DEFAULT_MATCHES: usize = 8;
/// Longest tool description returned.
const DESCRIPTION_CAP: usize = 400;
/// A started server not called this long is stopped; the next call starts it again.
const IDLE_STOP: Duration = Duration::from_secs(300);

/// The gateway state: the servers it fronts and those already running.
pub struct Gateway {
    servers: Vec<McpServer>,
    live: HashMap<String, Upstream>,
    /// When each running server was last started or called (`reap`).
    used: HashMap<String, Instant>,
    failed: HashMap<String, String>,
    cache: ToolCache,
    source: Option<admin::Source>,
}

/// Servers the gateway can front: stdio entries with a command and http entries with a url.
fn fronted(s: &McpServer) -> bool {
    let filled = |v: Option<&str>| v.is_some_and(|c| !c.trim().is_empty());
    match s.transport {
        McpTransport::Stdio => filled(s.command.as_deref()),
        McpTransport::Http => filled(s.url.as_deref()),
        McpTransport::Sse => false,
    }
}

impl Gateway {
    /// Fronts `servers` (stdio entries with a command and http entries with a url; others are ignored).
    #[must_use]
    pub fn new(servers: Vec<McpServer>) -> Self {
        Self {
            servers: servers.into_iter().filter(fronted).collect(),
            live: HashMap::new(),
            used: HashMap::new(),
            failed: HashMap::new(),
            cache: ToolCache::empty(),
            source: None,
        }
    }

    /// Fronts the servers of `agent` in `<home>/mcp.json` (plus connectors) and can reload them; an invalid
    /// `mcp.json` leaves it empty, with the error shown by `mcp_servers`.
    #[must_use]
    pub fn from_home(home: &Path, agent: &str) -> Self {
        let mut source = admin::Source::new(home, agent);
        let servers = load_servers(home, agent).unwrap_or_else(|error| {
            source.error = Some(error);
            Vec::new()
        });
        let mut gateway = Self::new(servers).with_cache(home);
        gateway.source = Some(source);
        gateway
    }

    /// Reads and keeps the tool lists of `<home>/cache/mcp-tools.json`.
    #[must_use]
    pub fn with_cache(mut self, home: &Path) -> Self {
        self.cache = ToolCache::load(home);
        self
    }

    fn names(&self) -> Vec<&str> {
        self.servers.iter().map(|s| s.name.as_str()).collect()
    }

    /// Starts every fronted server in `only` (all when empty) that is not running, in parallel; with `listing`
    /// a server whose tool list is cached is left stopped.
    fn ensure(&mut self, only: Option<&str>, listing: bool) {
        self.live.retain(|_, up| up.alive());
        let todo: Vec<&McpServer> = self
            .servers
            .iter()
            .filter(|s| only.map_or(true, |name| s.name == name))
            .filter(|s| !self.live.contains_key(&s.name))
            .filter(|s| !(listing && self.cache.get(s).is_some()))
            .collect();
        let started: Vec<(String, Result<Upstream, String>)> = std::thread::scope(|scope| {
            let jobs: Vec<_> = todo
                .iter()
                .map(|s| (s.name.clone(), scope.spawn(|| Upstream::start(s))))
                .collect();
            jobs.into_iter()
                .map(|(name, job)| {
                    let result = job.join().unwrap_or_else(|_| Err("start panicked".into()));
                    (name, result)
                })
                .collect()
        });
        for (name, result) in started {
            match result {
                Ok(up) => {
                    if let Some(server) = self.servers.iter().find(|s| s.name == name) {
                        self.cache.put(server, &up.tools);
                    }
                    self.failed.remove(&name);
                    self.used.insert(name.clone(), Instant::now());
                    self.live.insert(name, up);
                }
                Err(error) => {
                    self.failed.insert(name, error);
                }
            }
        }
    }

    fn find(&mut self, args: &Value) -> Value {
        let server = args.get("server").and_then(Value::as_str);
        self.ensure(server, true);
        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(DEFAULT_MATCHES)
            .clamp(1, MAX_MATCHES);
        let words: Vec<String> = args
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect();
        let mut hits: Vec<(usize, &str, &Value)> = Vec::new();
        for s in &self.servers {
            let name = &s.name;
            if server.is_some_and(|only| only != name) {
                continue;
            }
            let tools = match self.live.get(name) {
                Some(up) => &up.tools,
                None => match self.cache.get(s) {
                    Some(tools) => tools,
                    None => continue,
                },
            };
            for tool in tools {
                let score = score(tool, name, &words);
                if score > 0 || words.is_empty() {
                    hits.push((score, name.as_str(), tool));
                }
            }
        }
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        let total = hits.len();
        let tools: Vec<Value> = hits
            .into_iter()
            .take(limit)
            .map(|(_, server, tool)| {
                let description: String = tool
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .chars()
                    .take(DESCRIPTION_CAP)
                    .collect();
                json!({
                    "server": server,
                    "tool": tool.get("name").cloned().unwrap_or(Value::Null),
                    "description": description,
                    "inputSchema": tool.get("inputSchema").cloned().unwrap_or_else(|| json!({}))
                })
            })
            .collect();
        let unavailable: Value = self
            .failed
            .iter()
            .filter(|(name, _)| server.map_or(true, |s| s == name.as_str()))
            .map(|(name, error)| (name.clone(), Value::String(error.clone())))
            .collect::<serde_json::Map<_, _>>()
            .into();
        json!({"matches": total, "tools": tools, "unavailable": unavailable})
    }

    fn call(&mut self, args: &Value) -> Result<Value, String> {
        let server = args
            .get("server")
            .and_then(Value::as_str)
            .ok_or("`server` is required")?;
        let tool = args
            .get("tool")
            .and_then(Value::as_str)
            .ok_or("`tool` is required")?;
        if !self.servers.iter().any(|s| s.name == server) {
            return Err(format!(
                "unknown server {server}; servers: {}",
                self.names().join(", ")
            ));
        }
        let arguments = args.get("arguments").cloned().unwrap_or_else(|| json!({}));
        self.ensure(Some(server), false);
        self.used.insert(server.to_owned(), Instant::now());
        let up = self.live.get_mut(server).ok_or_else(|| {
            let why = self.failed.get(server).map_or("", String::as_str);
            format!("server {server} is not available: {why}")
        })?;
        up.call(tool, &arguments)
    }

    fn definitions(&self) -> Value {
        let servers = if self.servers.is_empty() {
            "none yet: add one with mcp_add".to_owned()
        } else {
            self.names().join(", ")
        };
        let mut tools = json!([
            {
                "name": "find_tools",
                "description": format!("Search the tools of the user's other MCP servers ({servers}). Returns matching tools with their input schema; then run one with call_tool."),
                "inputSchema": {"type": "object", "properties": {
                    "query": {"type": "string", "description": "What you need, e.g. \"deploy application\""},
                    "server": {"type": "string", "description": "Only this server"},
                    "limit": {"type": "integer"}
                }, "required": []},
                "_meta": {"antigravity/alwaysLoad": true}
            },
            {
                "name": "call_tool",
                "description": "Run a tool found with find_tools: server, tool name and its arguments object.",
                "inputSchema": {"type": "object", "properties": {
                    "server": {"type": "string"},
                    "tool": {"type": "string"},
                    "arguments": {"type": "object"}
                }, "required": ["server", "tool"]},
                "_meta": {"antigravity/alwaysLoad": true}
            }
        ]);
        if self.source.is_some() {
            if let Some(list) = tools.as_array_mut() {
                list.extend(admin::definitions());
            }
        }
        tools
    }

    /// Answer to one JSON-RPC request; `None` for notifications.
    pub fn handle(&mut self, request: &Value) -> Option<Value> {
        let id = request.get("id")?.clone();
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": params.get("protocolVersion").cloned().unwrap_or_else(|| json!("2025-06-18")),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": harness_agent_config::overlay::GATEWAY_SERVER, "version": env!("CARGO_PKG_VERSION")},
                "instructions": format!("Tools of the user's MCP servers {} are reached through this server: call find_tools with what you need, then call_tool. To add, change, remove or reload MCP servers use mcp_templates, mcp_add, mcp_remove, mcp_enable and mcp_reload instead of editing mcp.json; they take effect at once, without restarting Harness.", self.names().join(", "))
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": self.definitions()})),
            "tools/call" => {
                let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                let name = params.get("name").and_then(Value::as_str);
                if matches!(name, Some("find_tools" | "call_tool")) {
                    self.refresh_if_changed();
                }
                Ok(match name {
                    Some("find_tools") => text_result(&self.find(&args).to_string(), false),
                    Some("call_tool") => match self.call(&args) {
                        Ok(result) => result,
                        Err(error) => text_result(&error, true),
                    },
                    Some(tool) if self.source.is_some() && admin::TOOLS.contains(&tool) => {
                        match self.admin(tool, &args) {
                            Ok(result) => text_result(&result.to_string(), false),
                            Err(error) => text_result(&error, true),
                        }
                    }
                    other => text_result(&format!("unknown tool {other:?}"), true),
                })
            }
            _ => Err(json!({"code": -32601, "message": format!("unknown method {method}")})),
        };
        Some(match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
        })
    }

    /// Stops servers not called for `idle` (dropping an `Upstream` ends its process).
    fn reap(&mut self, idle: Duration) {
        let used = &self.used;
        self.live
            .retain(|name, _| used.get(name).is_some_and(|t| t.elapsed() < idle));
        let live = &self.live;
        self.used.retain(|name, _| live.contains_key(name));
    }

    /// Serves MCP over newline-delimited JSON until `input` ends, stopping idle servers meanwhile.
    ///
    /// # Errors
    /// Reading `input` or writing `output` failed.
    pub fn serve(
        &mut self,
        input: impl BufRead + Send + 'static,
        mut output: impl Write,
    ) -> std::io::Result<()> {
        // 修复：网关按需启动的上游服务（如 graphify-mcp，几百 MB）原先一直活到会话结束；闲置 5 分钟就停掉。
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in input.lines() {
                let end = line.is_err();
                if tx.send(line).is_err() || end {
                    break;
                }
            }
        });
        loop {
            let line = match rx.recv_timeout(Duration::from_secs(60)) {
                Ok(line) => line?,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    self.reap(IDLE_STOP);
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            };
            let Ok(request) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            if let Some(reply) = self.handle(&request) {
                writeln!(output, "{reply}")?;
                output.flush()?;
            }
        }
    }
}

fn text_result(text: &str, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

/// Query words found in the tool name (3 each) or its server name / description (1 each).
fn score(tool: &Value, server: &str, words: &[String]) -> usize {
    let name = tool
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_lowercase();
    let rest = format!(
        "{} {}",
        server.to_lowercase(),
        tool.get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_lowercase()
    );
    words
        .iter()
        .map(|w| {
            if name.contains(w.as_str()) {
                3
            } else {
                usize::from(rest.contains(w.as_str()))
            }
        })
        .sum()
}

#[cfg(test)]
mod tests;
