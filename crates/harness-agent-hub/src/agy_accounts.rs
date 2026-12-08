//! Antigravity (agy) account list. Each account is its own isolated agy profile ([`crate::agy_profile`]); the
//! base `agy` agent is the [`DEFAULT`] account, every other account gets an `agy-account-<id>` agent.
//!
//! Owner: the hub owns `<home>/agy_accounts.json` (names and order only, no secrets). Logins live in each
//! profile's token file, written by agy itself. The user's own agy login is never read, imported or swapped.

use std::collections::HashSet;
use std::path::Path;

use harness_core_api::{AgyAccountInfo, AgyAccounts, ApiError};
use serde::{Deserialize, Serialize};

use crate::agy_profile::{self, DEFAULT};

pub(crate) const AGY_ACCOUNTS_FILE: &str = "agy_accounts.json";
const NAME_MAX: usize = 40;
const SLUG_MAX: usize = 24;
const DEFAULT_NAME: &str = "Default";

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AgyFile {
    #[serde(default)]
    pub accounts: Vec<AgyEntry>,
    /// The account the base agent's card shows as selected (informational only: nothing is swapped).
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub order: Vec<String>,
    /// Left over from the credential-swap accounts; always cleared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AgyEntry {
    pub id: String,
    pub name: String,
    pub created_ms: i64,
}

pub(crate) async fn load(home: &Path) -> Result<AgyFile, ApiError> {
    let path = home.join(AGY_ACCOUNTS_FILE);
    let mut file = match tokio::fs::read(&path).await {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| ApiError::Storage(format!("{}: {e}", path.display())))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => AgyFile::default(),
        Err(e) => return Err(ApiError::Storage(format!("{}: {e}", path.display()))),
    };
    file.normalize();
    Ok(file)
}

pub(crate) async fn save(home: &Path, file: &AgyFile) -> Result<(), ApiError> {
    let path = home.join(AGY_ACCOUNTS_FILE);
    let tmp = home.join(format!("{AGY_ACCOUNTS_FILE}.tmp"));
    let bytes = serde_json::to_vec_pretty(file).map_err(|e| ApiError::Internal(e.to_string()))?;
    let storage = |e: std::io::Error| ApiError::Storage(format!("{}: {e}", path.display()));
    tokio::fs::create_dir_all(home).await.map_err(storage)?;
    tokio::fs::write(&tmp, bytes).await.map_err(storage)?;
    tokio::fs::rename(&tmp, &path).await.map_err(storage)
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= SLUG_MAX {
            break;
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() {
        "account".into()
    } else {
        out
    }
}

impl AgyFile {
    fn contains(&self, id: &str) -> bool {
        self.accounts.iter().any(|a| a.id == id)
    }

    /// Puts the [`DEFAULT`] account first, keeps `order` a permutation of the account ids and drops dangling
    /// references.
    pub(crate) fn normalize(&mut self) {
        if !self.contains(DEFAULT) {
            self.accounts.insert(
                0,
                AgyEntry {
                    id: DEFAULT.into(),
                    name: DEFAULT_NAME.into(),
                    created_ms: 0,
                },
            );
        }
        let ids: Vec<String> = self.accounts.iter().map(|a| a.id.clone()).collect();
        let mut seen = HashSet::new();
        self.order
            .retain(|id| ids.contains(id) && seen.insert(id.clone()));
        for id in ids {
            if !self.order.contains(&id) {
                self.order.push(id);
            }
        }
        if self.active.as_ref().is_some_and(|id| !self.contains(id)) {
            self.active = None;
        }
        self.pending = None;
    }

    pub(crate) fn add(&mut self, name: &str, now_ms: i64) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX {
            return Err(format!("name must be 1-{NAME_MAX} characters"));
        }
        let stem = slug(name);
        let mut id = stem.clone();
        let mut n = 2;
        while self.contains(&id) || id == DEFAULT {
            id = format!("{stem}-{n}");
            n += 1;
        }
        self.accounts.push(AgyEntry {
            id: id.clone(),
            name: name.to_owned(),
            created_ms: now_ms,
        });
        self.normalize();
        Ok(id)
    }

    pub(crate) fn set_order(&mut self, order: Vec<String>) {
        self.order = order;
        self.normalize();
    }

    /// Removes an account (not [`DEFAULT`]); the caller deletes its profile folder.
    pub(crate) fn remove(&mut self, id: &str) -> Result<(), String> {
        if id == DEFAULT {
            return Err("the Default account belongs to the Antigravity agent and stays".into());
        }
        if !self.contains(id) {
            return Err(format!("no Antigravity account {id}"));
        }
        self.accounts.retain(|a| a.id != id);
        self.normalize();
        Ok(())
    }

    pub(crate) fn require(&self, id: &str) -> Result<(), String> {
        if self.contains(id) {
            Ok(())
        } else {
            Err(format!("no Antigravity account {id}"))
        }
    }
}

/// The list for the Agents page: signed in = the profile has agy's login file.
pub(crate) fn view(home: &Path, file: &AgyFile, exhausted: &HashSet<String>) -> AgyAccounts {
    let accounts = file
        .accounts
        .iter()
        .map(|a| AgyAccountInfo {
            id: a.id.clone(),
            name: a.name.clone(),
            created_ms: a.created_ms,
            signed_in: agy_profile::signed_in(home, &a.id),
            active: file.active.as_deref() == Some(a.id.as_str()),
            exhausted: exhausted.contains(&a.id),
        })
        .collect();
    AgyAccounts {
        available: true,
        accounts,
        order: file.order.clone(),
        live_signed_in: false,
        pending: None,
    }
}

#[cfg(test)]
#[path = "agy_accounts_tests.rs"]
mod tests;
