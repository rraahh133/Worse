use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// How a session's model is chosen: the ACP model list (`set_model`) or the agent's "model" config option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelVia {
    List,
    Config,
}

/// A session's own model and effort from before Machine mode switched them (restored when it ends).
#[derive(Debug, Clone, Default)]
pub(crate) struct Saved {
    pub model: Option<(ModelVia, String)>,
    pub effort: Option<String>,
}

#[must_use]
pub fn gate_dir(home: &Path) -> PathBuf {
    home.join("machine")
}

#[must_use]
pub fn gate_name(session: &str) -> String {
    session
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[must_use]
pub fn gate_path(home: &Path, session: &str) -> PathBuf {
    gate_dir(home).join(gate_name(session))
}

pub(crate) struct Machine {
    home: PathBuf,
    on: Mutex<HashSet<String>>,
    /// Session → its own model/effort while the Machine mode model runs (memory only).
    saved: Mutex<HashMap<String, Saved>>,
}

impl Machine {
    pub(crate) async fn load(home: &Path) -> Self {
        let mut on = HashSet::new();
        if let Ok(mut dir) = tokio::fs::read_dir(gate_dir(home)).await {
            while let Ok(Some(entry)) = dir.next_entry().await {
                if let Some(name) = entry.file_name().to_str() {
                    on.insert(name.to_owned());
                }
            }
        }
        Self {
            home: home.to_path_buf(),
            on: Mutex::new(on),
            saved: Mutex::new(HashMap::new()),
        }
    }

    /// Keeps `saved` for `session` unless something is already kept (a second "on" must not overwrite it).
    pub(crate) fn keep(&self, session: &str, saved: Saved) {
        if let Ok(mut map) = self.saved.lock() {
            map.entry(session.to_owned()).or_insert(saved);
        }
    }

    pub(crate) fn take_saved(&self, session: &str) -> Option<Saved> {
        self.saved.lock().ok()?.remove(session)
    }

    pub(crate) fn is_on(&self, session: &str) -> bool {
        let name = gate_name(session);
        self.on.lock().is_ok_and(|set| set.contains(&name))
    }

    pub(crate) async fn set(&self, session: &str, on: bool) -> std::io::Result<()> {
        let path = gate_path(&self.home, session);
        if on {
            tokio::fs::create_dir_all(gate_dir(&self.home)).await?;
            tokio::fs::write(&path, b"on").await?;
        } else {
            match tokio::fs::remove_file(&path).await {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        if let Ok(mut set) = self.on.lock() {
            let name = gate_name(session);
            if on {
                set.insert(name);
            } else {
                set.remove(&name);
            }
        }
        Ok(())
    }
}
