//! Tool lists of the fronted servers, kept in `<home>/cache/mcp-tools.json` so `find_tools` answers without
//! starting a server. An entry is valid while the server's command and args (or url) are unchanged; env (keys) is never
//! written.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use harness_agent_config::McpServer;
use serde_json::{json, Value};

pub(super) struct ToolCache {
    path: Option<PathBuf>,
    entries: HashMap<String, (String, Vec<Value>)>,
}

fn fingerprint(server: &McpServer) -> String {
    match &server.url {
        Some(url) if server.command.is_none() => json!([url]).to_string(),
        _ => json!([server.command, server.args]).to_string(),
    }
}

impl ToolCache {
    pub(super) fn empty() -> Self {
        Self {
            path: None,
            entries: HashMap::new(),
        }
    }

    pub(super) fn load(home: &Path) -> Self {
        let path = home.join("cache").join("mcp-tools.json");
        let entries = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .map(|map| {
                map.into_iter()
                    .filter_map(|(name, entry)| {
                        let print = entry.get("fingerprint")?.as_str()?.to_owned();
                        let tools = entry.get("tools")?.as_array()?.clone();
                        Some((name, (print, tools)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            path: Some(path),
            entries,
        }
    }

    pub(super) fn get(&self, server: &McpServer) -> Option<&Vec<Value>> {
        self.entries
            .get(&server.name)
            .filter(|(print, _)| *print == fingerprint(server))
            .map(|(_, tools)| tools)
    }

    pub(super) fn put(&mut self, server: &McpServer, tools: &[Value]) {
        if self.get(server).is_some_and(|old| old.as_slice() == tools) {
            return;
        }
        self.entries
            .insert(server.name.clone(), (fingerprint(server), tools.to_vec()));
        let Some(path) = &self.path else { return };
        let map: serde_json::Map<String, Value> = self
            .entries
            .iter()
            .map(|(name, (print, tools))| {
                (name.clone(), json!({"fingerprint": print, "tools": tools}))
            })
            .collect();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, Value::Object(map).to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}
