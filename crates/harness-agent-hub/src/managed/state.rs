//! `<home>/tools/acp/state.json`: which version of each owned agent runs. This module is its only writer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

const FILE: &str = "state.json";

/// Launch program → executable of the owned copy, read by every program lookup.
static CURRENT: RwLock<BTreeMap<String, PathBuf>> = RwLock::new(BTreeMap::new());

/// The version in use of one owned agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Owned {
    pub(super) version: String,
    /// Executable, relative to the folder of `state.json`.
    pub(super) program: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Saved {
    /// Launch program (`codex-acp`) → its owned copy.
    pub(super) owned: BTreeMap<String, Owned>,
    /// Agent id → newest version seen.
    pub(super) latest: BTreeMap<String, String>,
    /// Unix seconds of the last completed check.
    pub(super) last_check: i64,
    /// The user agreed that installs outside Harness are removed once the owned copy works.
    pub(super) remove_old: bool,
}

/// Reads the state; entries whose executable is gone are dropped, so the launch falls back to PATH.
pub(super) fn load(root: &Path) -> Saved {
    let mut saved: Saved = std::fs::read(root.join(FILE))
        .ok()
        .and_then(|bytes| {
            serde_json::from_slice(&bytes)
                .map_err(|error| tracing::warn!(%error, "agent update state ignored"))
                .ok()
        })
        .unwrap_or_default();
    saved
        .owned
        .retain(|_, owned| root.join(&owned.program).is_file());
    saved
}

pub(super) fn save(root: &Path, saved: &Saved) -> Result<(), String> {
    let path = root.join(FILE);
    let tmp = root.join(format!("{FILE}.tmp"));
    let bytes = serde_json::to_vec_pretty(saved).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(root)
        .and_then(|()| std::fs::write(&tmp, bytes))
        .and_then(|()| std::fs::rename(&tmp, &path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Makes the owned copies of `saved` the ones program lookups return.
pub(super) fn publish(root: &Path, saved: &Saved) {
    if let Ok(mut current) = CURRENT.write() {
        for (program, owned) in &saved.owned {
            current.insert(program.clone(), root.join(&owned.program));
        }
    }
}

/// Executable of the owned copy of `program`.
pub(crate) fn program(program: &str) -> Option<PathBuf> {
    let path = CURRENT.read().ok()?.get(program).cloned()?;
    path.is_file().then_some(path)
}
