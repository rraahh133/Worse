//! Agents Harness keeps up to date (API 0.41.0, Settings > Agent updates).

use serde::{Deserialize, Serialize};

use crate::types::AgentId;

/// What is going on with one agent's version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentUpdateState {
    /// The newest version is not known yet.
    #[default]
    Unchecked,
    UpToDate,
    Available,
    /// Downloading or installing; `detail` is the current step.
    Working,
    /// Installed; the agent restarts on it when its turns are done.
    Waiting,
    /// `detail` says why.
    Failed,
    /// Runs from a path the user chose; Harness does not touch it.
    Manual,
    NotInstalled,
}

/// One installed agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUpdate {
    pub id: AgentId,
    pub name: String,
    pub installed: Option<String>,
    pub latest: Option<String>,
    pub state: AgentUpdateState,
    #[serde(default)]
    pub detail: Option<String>,
    /// Where the running copy is.
    #[serde(default)]
    pub place: Option<String>,
    /// Where new versions come from.
    #[serde(default)]
    pub source: String,
}

/// An install outside the Harness folder that the Harness copy replaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OldAgentCopy {
    pub name: String,
    pub version: Option<String>,
    pub place: String,
}

/// Every agent with its version, plus the state of the check.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUpdates {
    /// New versions are installed without asking.
    pub automatic: bool,
    pub checking: bool,
    /// Unix seconds of the last completed check.
    pub last_check: Option<i64>,
    /// Why the last check did not complete.
    pub error: Option<String>,
    pub agents: Vec<AgentUpdate>,
    /// Old copies that can go now, because the Harness copy works.
    pub old: Vec<OldAgentCopy>,
    /// The user agreed to removing old copies, now and after later updates.
    pub remove_old: bool,
    /// Why an old copy is still there.
    pub old_error: Option<String>,
}
