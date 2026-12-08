//! `<store>/installed.json`: the agents the store installed (only writer: this module).

use std::collections::BTreeMap;
use std::path::Path;

use harness_core_api::{StoreKind, StoreSource};
use serde::{Deserialize, Serialize};

pub(super) const INSTALLED_FILE: &str = "installed.json";

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub(super) struct InstalledFile {
    #[serde(default)]
    pub(super) agents: Vec<Record>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Record {
    pub(super) id: String,
    pub(super) name: String,
    #[serde(default)]
    pub(super) version: String,
    pub(super) kind: Option<StoreKind>,
    pub(super) source: StoreSource,
    /// Absolute path of the executable (or a command on PATH, like `uvx`).
    pub(super) program: String,
    #[serde(default)]
    pub(super) args: Vec<String>,
    /// May hold user keys: never logged ([`std::fmt::Debug`] prints the names only).
    #[serde(default)]
    pub(super) env: BTreeMap<String, String>,
    #[serde(default)]
    pub(super) failover: bool,
    #[serde(default)]
    pub(super) installed_at: i64,
    /// Folder under the store that holds the agent's files (removed on uninstall).
    pub(super) dir: Option<String>,
}

impl std::fmt::Debug for Record {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Record")
            .field("id", &self.id)
            .field("version", &self.version)
            .field("program", &self.program)
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl InstalledFile {
    pub(super) fn get(&self, id: &str) -> Option<&Record> {
        self.agents.iter().find(|r| r.id == id)
    }

    /// Replaces the record with the same id (keeping its failover choice and env) or appends it.
    pub(super) fn put(&mut self, mut record: Record) {
        if let Some(slot) = self.agents.iter_mut().find(|r| r.id == record.id) {
            record.failover = slot.failover;
            for (k, v) in &slot.env {
                record.env.entry(k.clone()).or_insert_with(|| v.clone());
            }
            *slot = record;
        } else {
            self.agents.push(record);
        }
    }
}

/// Reads the file; a missing file is empty, a broken one is an error (never silently overwritten).
pub(super) async fn load(store_dir: &Path) -> Result<InstalledFile, String> {
    let path = store_dir.join(INSTALLED_FILE);
    match tokio::fs::read(&path).await {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(InstalledFile::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Atomic write (tmp + rename); owner-only on Unix because `env` may hold keys.
pub(super) async fn save(store_dir: &Path, file: &InstalledFile) -> Result<(), String> {
    let path = store_dir.join(INSTALLED_FILE);
    let tmp = store_dir.join(format!("{INSTALLED_FILE}.tmp"));
    let io = |e: std::io::Error| format!("{}: {e}", path.display());
    let bytes = serde_json::to_vec_pretty(file).map_err(|e| e.to_string())?;
    tokio::fs::create_dir_all(store_dir).await.map_err(io)?;
    tokio::fs::write(&tmp, bytes).await.map_err(io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        tokio::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))
            .await
            .map_err(io)?;
    }
    tokio::fs::rename(&tmp, &path).await.map_err(io)
}
