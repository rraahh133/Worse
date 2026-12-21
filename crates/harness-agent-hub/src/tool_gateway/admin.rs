//! MCP setup tools of `harness-tools`: list, add (from a template), remove, enable and reload the user's
//! servers in `<HARNESS_HOME>/mcp.json` while the session runs. Writes go through the overlay write plan of
//! `harness-agent-config` (conflict check, atomic write, reserved names refused), never a raw file write.
//! After a write the gateway reloads itself, so `find_tools` / `call_tool` reach the new server at once.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use harness_agent_config::{overlay, plugin_read, ConfigPaths, McpServer, McpTransport};
use serde_json::{json, Map, Value};

use super::{fronted, templates, Gateway};
use crate::helpers::{Helper, HelperLaunch};

mod defs;
pub(super) use defs::definitions;

pub(super) const TOOLS: [&str; 6] = [
    "mcp_servers",
    "mcp_templates",
    "mcp_add",
    "mcp_remove",
    "mcp_enable",
    "mcp_reload",
];
/// Shown instead of env / header values.
const MASK: &str = "***";

/// Where the gateway's servers come from, so it can read them again.
pub(super) struct Source {
    home: PathBuf,
    agent: String,
    stamp: Option<SystemTime>,
    pub(super) error: Option<String>,
}

impl Source {
    pub(super) fn new(home: &Path, agent: &str) -> Self {
        Self {
            home: home.to_path_buf(),
            agent: agent.to_owned(),
            stamp: stamp(home),
            error: None,
        }
    }
}

fn stamp(home: &Path) -> Option<SystemTime> {
    std::fs::metadata(home.join(overlay::OVERLAY_FILE))
        .and_then(|m| m.modified())
        .ok()
}

fn block<F: Future>(future: F) -> Result<F::Output, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map(|rt| rt.block_on(future))
        .map_err(|e| e.to_string())
}

/// Enabled overlay servers of `agent` plus the connector bridges (this process is the Harness exe).
///
/// # Errors
/// Unreadable or invalid `mcp.json`.
pub fn load_servers(home: &Path, agent: &str) -> Result<Vec<McpServer>, String> {
    let mut servers = block(overlay::servers(home, agent))?.map_err(|e| e.to_string())?;
    if let Ok(exe) = std::env::current_exe() {
        let launch = HelperLaunch::SelfExe { program: exe };
        let args = launch.args(Helper::Connector);
        let connectors = block(harness_connectors::servers(
            home,
            launch.program(Helper::Connector),
            &args,
        ))
        .unwrap_or_default();
        servers.retain(|s| !connectors.iter().any(|c| c.name == s.name));
        servers.extend(connectors);
    }
    if !servers.iter().any(|s| s.name == crate::graphify::MCP_NAME) {
        servers.extend(crate::graphify::gateway_server());
    }
    Ok(servers)
}

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn masked(map: &std::collections::BTreeMap<String, String>) -> Value {
    map.keys()
        .map(|k| (k.clone(), Value::String(MASK.into())))
        .collect::<Map<_, _>>()
        .into()
}

/// `string → set`, `null → remove`, the mask → keep the stored value.
fn merge(target: &mut std::collections::BTreeMap<String, String>, patch: Option<&Value>) {
    for (key, value) in patch.and_then(Value::as_object).into_iter().flatten() {
        match value {
            Value::Null => {
                target.remove(key);
            }
            Value::String(v) if v == MASK => {}
            Value::String(v) => {
                target.insert(key.clone(), v.clone());
            }
            other => {
                target.insert(key.clone(), other.to_string());
            }
        }
    }
}

fn strings(value: &Value) -> Option<Vec<String>> {
    value.as_array().map(|items| {
        items
            .iter()
            .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
            .collect()
    })
}

impl Gateway {
    /// Reads `mcp.json` again when it changed on disk since the last read (an edit by hand or by the UI).
    pub(super) fn refresh_if_changed(&mut self) {
        let changed = self
            .source
            .as_ref()
            .is_some_and(|s| stamp(&s.home) != s.stamp);
        if changed {
            let _ = self.reload();
        }
    }

    /// Re-reads the servers: new ones become reachable, removed or edited ones are stopped (edited ones start
    /// again on next use), unchanged running ones keep running.
    pub(super) fn reload(&mut self) -> Result<Value, String> {
        let source = self
            .source
            .as_mut()
            .ok_or("this gateway was started without mcp.json")?;
        source.stamp = stamp(&source.home);
        let fresh = match load_servers(&source.home, &source.agent) {
            Ok(servers) => {
                source.error = None;
                servers
            }
            Err(error) => {
                source.error = Some(error.clone());
                return Err(format!("mcp.json is invalid, nothing reloaded: {error}"));
            }
        };
        let fresh: Vec<McpServer> = fresh.into_iter().filter(fronted).collect();
        let mut added = Vec::new();
        let mut changed = Vec::new();
        for server in &fresh {
            match self.servers.iter().find(|o| o.name == server.name) {
                None => added.push(server.name.clone()),
                Some(old) if old != server => changed.push(server.name.clone()),
                Some(_) => {}
            }
        }
        let removed: Vec<String> = self
            .servers
            .iter()
            .filter(|o| !fresh.iter().any(|s| s.name == o.name))
            .map(|o| o.name.clone())
            .collect();
        for name in changed.iter().chain(&removed) {
            // 修复：配置改了的服务器要停掉旧进程，下次调用时按新配置重新启动。
            self.live.remove(name);
        }
        self.failed.clear();
        self.servers = fresh;
        Ok(json!({"added": added, "changed": changed, "removed": removed, "servers": self.names()}))
    }

    /// Runs one setup tool.
    pub(super) fn admin(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        match tool {
            "mcp_reload" => self.reload(),
            "mcp_templates" => Ok(templates::list(text(args, "query").unwrap_or_default())),
            "mcp_servers" => self.list(),
            "mcp_add" => self.add(args),
            "mcp_remove" => self.remove(args),
            "mcp_enable" => self.enable(args),
            other => Err(format!("unknown tool {other}")),
        }
    }

    fn home(&self) -> Result<PathBuf, String> {
        self.source
            .as_ref()
            .map(|s| s.home.clone())
            .ok_or_else(|| "this gateway was started without mcp.json".into())
    }

    fn entries(&self) -> Result<Vec<McpServer>, String> {
        block(overlay::entries(&self.home()?))?.map_err(|e| e.to_string())
    }

    fn write(&self, upserts: &[McpServer], removes: &[String]) -> Result<(), String> {
        let home = self.home()?;
        let paths = ConfigPaths::for_home(&home, &home, None);
        block(async {
            let plan = plugin_read::plan_overlay(&paths, upserts, removes).await?;
            harness_agent_config::apply(&plan).await
        })?
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    fn status(&self, server: &McpServer) -> (&'static str, Option<String>) {
        let agent = self.source.as_ref().map_or("", |s| s.agent.as_str());
        if self.live.contains_key(&server.name) {
            ("running", None)
        } else if let Some(error) = self.failed.get(&server.name) {
            ("failed", Some(error.clone()))
        } else if self.servers.iter().any(|s| s.name == server.name) {
            ("ready", None)
        } else if server.enabled == Some(false) {
            ("disabled", None)
        } else if !server.agents.is_empty() && !server.agents.iter().any(|a| a == agent) {
            ("other agents only", None)
        } else if server.transport == McpTransport::Sse {
            (
                "sse: passed to the agent directly, needs a new session",
                None,
            )
        } else {
            ("not loaded: call mcp_reload", None)
        }
    }

    fn tool_count(&self, server: &McpServer) -> Option<usize> {
        self.live
            .get(&server.name)
            .map(|up| up.tools.len())
            .or_else(|| self.cache.get(server).map(Vec::len))
    }

    fn list(&self) -> Result<Value, String> {
        let home = self.home()?;
        let entries = self.entries()?;
        let mut rows: Vec<Value> = entries
            .iter()
            .map(|s| {
                let (status, error) = self.status(s);
                json!({
                    "name": s.name, "transport": s.transport, "command": s.command, "args": s.args,
                    "url": s.url, "env": masked(&s.env), "headers": masked(&s.headers),
                    "enabled": s.enabled != Some(false), "agents": s.agents,
                    "status": status, "error": error, "tools": self.tool_count(s)
                })
            })
            .collect();
        for s in self
            .servers
            .iter()
            .filter(|s| !entries.iter().any(|e| e.name == s.name))
        {
            let (status, error) = self.status(s);
            rows.push(
                json!({"name": s.name, "kind": "connector (managed in Harness settings)",
                "status": status, "error": error, "tools": self.tool_count(s)}),
            );
        }
        let error = self.source.as_ref().and_then(|s| s.error.clone());
        Ok(
            json!({"file": home.join(overlay::OVERLAY_FILE), "error": error, "servers": rows,
            "note": "env and header values are hidden; pass \"***\" to keep one when updating"}),
        )
    }

    fn add(&mut self, args: &Value) -> Result<Value, String> {
        let name = text(args, "name").ok_or("`name` is required")?.to_owned();
        if !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        {
            return Err("`name` may only use letters, digits, '-', '_' and '.'".into());
        }
        if overlay::is_builtin(&name) {
            return Err(format!("{name} is a built-in Harness server"));
        }
        let existing = self.entries()?.into_iter().find(|s| s.name == name);
        let updated = existing.is_some();
        let mut server = match text(args, "template") {
            Some(id) => {
                let mut base = templates::server(id)?;
                // 用模板覆盖已有条目时保留原来的 env/headers（里面多半是密钥）。
                if let Some(old) = &existing {
                    base.env.extend(old.env.clone());
                    base.agents.clone_from(&old.agents);
                }
                base
            }
            None => existing.unwrap_or_default(),
        };
        server.name.clone_from(&name);
        if let Some(command) = text(args, "command") {
            server.command = Some(command.to_owned());
            server.transport = McpTransport::Stdio;
        }
        if let Some(url) = text(args, "url") {
            server.url = Some(url.to_owned());
            if server.transport == McpTransport::Stdio {
                server.transport = McpTransport::Http;
            }
        }
        match text(args, "transport") {
            Some("stdio") => server.transport = McpTransport::Stdio,
            Some("http") => server.transport = McpTransport::Http,
            Some("sse") => server.transport = McpTransport::Sse,
            Some(other) => return Err(format!("unknown transport {other} (stdio, http, sse)")),
            None => {}
        }
        if let Some(list) = args.get("args").and_then(strings) {
            server.args = list;
        }
        if let Some(list) = args.get("agents").and_then(strings) {
            server.agents = list;
        }
        merge(&mut server.env, args.get("env"));
        merge(&mut server.headers, args.get("headers"));
        if let Some(on) = args.get("enabled").and_then(Value::as_bool) {
            server.enabled = Some(on);
        }
        if let Some(values) = args.get("values").and_then(Value::as_object) {
            templates::fill(&mut server, values);
        }
        let missing = templates::unfilled(&server);
        if !missing.is_empty() {
            return Err(format!(
                "fill these placeholders with `values`: {}",
                missing.join(", ")
            ));
        }
        match server.transport {
            McpTransport::Stdio if server.command.is_none() => {
                return Err("a stdio server needs `command` (or a template)".into())
            }
            McpTransport::Http | McpTransport::Sse if server.url.is_none() => {
                return Err("an http/sse server needs `url`".into())
            }
            _ => {}
        }
        self.write(std::slice::from_ref(&server), &[])?;
        let reload = self.reload()?;
        let test = if args.get("test").and_then(Value::as_bool) == Some(false) {
            Value::Null
        } else {
            self.test(&name)
        };
        Ok(json!({"saved": name, "updated": updated, "reload": reload, "test": test}))
    }

    /// Starts `name` now and reports its tool count, or why it did not start.
    fn test(&mut self, name: &str) -> Value {
        if !self.servers.iter().any(|s| s.name == name) {
            return json!({"ok": false, "error": "not reachable through harness-tools (disabled, other agents only, or sse)"});
        }
        self.live.remove(name);
        self.ensure(Some(name), false);
        match (self.live.get(name), self.failed.get(name)) {
            (Some(up), _) => json!({"ok": true, "tools": up.tools.len(),
                "next": format!("find_tools {{\"server\": \"{name}\"}} lists them")}),
            (None, error) => json!({"ok": false, "error": error}),
        }
    }

    fn remove(&mut self, args: &Value) -> Result<Value, String> {
        let name = text(args, "name").ok_or("`name` is required")?.to_owned();
        if !self.entries()?.iter().any(|s| s.name == name) {
            return Err(format!("no server {name} in mcp.json"));
        }
        self.write(&[], std::slice::from_ref(&name))?;
        Ok(json!({"removed": name, "reload": self.reload()?}))
    }

    fn enable(&mut self, args: &Value) -> Result<Value, String> {
        let name = text(args, "name").ok_or("`name` is required")?;
        let on = args.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        let mut server = self
            .entries()?
            .into_iter()
            .find(|s| s.name == name)
            .ok_or_else(|| format!("no server {name} in mcp.json"))?;
        server.enabled = Some(on);
        self.write(std::slice::from_ref(&server), &[])?;
        Ok(json!({"name": name, "enabled": on, "reload": self.reload()?}))
    }
}
