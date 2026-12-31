//! Agent store: install ACP agents from the public ACP Registry (API 0.30.0, `docs/plans/agent-store.md`).

use serde::{Deserialize, Serialize};

use crate::types::AgentId;

mod updates;

pub use updates::{AgentUpdate, AgentUpdateState, AgentUpdates, OldAgentCopy};

/// How a registry agent is distributed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StoreKind {
    /// A per-platform archive or executable.
    Binary,
    /// An npm package (installed into a private prefix).
    Npx,
    /// A Python package run with `uvx`.
    Uvx,
}

/// Where an installed agent came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StoreSource {
    Registry,
    Custom,
}

/// One agent of the registry, as seen on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub repository: Option<String>,
    pub website: Option<String>,
    pub authors: Vec<String>,
    pub license: Option<String>,
    /// SVG icon URL (registry CDN).
    pub icon_url: Option<String>,
    /// The same logo cached on this machine (API 0.31.0), for the Store card.
    #[serde(default)]
    pub icon_path: Option<String>,
    /// The kind Harness would install here (binary first, then npx, then uvx).
    pub kind: Option<StoreKind>,
    /// Harness can install it on this machine.
    pub available: bool,
    /// Why not, when `available` is false.
    pub unavailable_reason: Option<String>,
    /// The download has a published sha256 (binary only; npm packages are checked by npm).
    pub checksum: bool,
    /// Host the files come from (`github.com`, `registry.npmjs.org`, …), shown before install.
    pub source_host: Option<String>,
    /// Set when this agent is already a Harness agent (built in, `agents.json` or a provider).
    pub configured_as: Option<AgentId>,
}

/// An agent installed through the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledAgent {
    pub id: AgentId,
    pub name: String,
    pub version: String,
    pub kind: Option<StoreKind>,
    pub source: StoreSource,
    /// Part of the running hub (false until the next start).
    pub loaded: bool,
    /// Takes part in automatic quota failover.
    pub failover: bool,
    /// Newer registry version, when there is one.
    pub update: Option<String>,
    /// Program and arguments it runs (no environment values).
    #[serde(default)]
    pub command: String,
    /// Names of the environment variables set for it (values never leave the hub).
    #[serde(default)]
    pub env_keys: Vec<String>,
}

/// One way an agent offers to sign in (ACP `initialize` → `authMethods`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// Terminal Auth: Harness opens a console running the agent's login; otherwise the agent signs in itself
    /// (ACP `authenticate`, usually through the browser).
    pub terminal: bool,
}

/// Sign-in state of one installed agent after an `AgentStoreOp::SignIn`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInState {
    pub id: String,
    pub methods: Vec<AuthMethod>,
    /// Outcome or hint to show ("Signed in", "A console window opened…", an error).
    pub message: Option<String>,
    /// Who the agent is signed in as, when it can tell (`OpenCode`: its saved providers; API 0.36.0).
    #[serde(default)]
    pub status: Option<String>,
}

/// Registry listing plus the installed agents.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStore {
    /// Registry platform key of this machine (`windows-x86_64`, …).
    pub platform: String,
    /// Unix ms of the cached registry; `None` when it was never fetched.
    pub fetched_at: Option<i64>,
    /// Last fetch failure (the cached listing is still returned).
    pub error: Option<String>,
    pub entries: Vec<StoreEntry>,
    pub installed: Vec<InstalledAgent>,
    /// Answer of the `SignIn` op that produced this listing.
    #[serde(default)]
    pub sign_in: Option<SignInState>,
    /// Answer of the update operations (API 0.41.0).
    #[serde(default)]
    pub updates: Option<AgentUpdates>,
}

/// Agent store operation; every op answers with the fresh [`AgentStore`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum AgentStoreOp {
    /// Cached listing; `refresh` fetches the registry first.
    List {
        #[serde(default)]
        refresh: bool,
    },
    /// Downloads and records a registry agent (progress as `EventKind::AgentStoreProgress`).
    Install {
        id: String,
    },
    /// Deletes an installed agent's files and record.
    Uninstall {
        id: String,
    },
    SetFailover {
        id: String,
        on: bool,
    },
    /// Records an ACP agent the registry does not list (any program that speaks ACP on stdio).
    AddCustom {
        id: String,
        name: String,
        program: String,
        #[serde(default)]
        args: Vec<String>,
    },
    /// Sets (`Some`) or removes (`None`) one environment variable of an installed agent.
    SetEnv {
        id: String,
        key: String,
        value: Option<String>,
    },
    /// `method: None` asks the agent for its sign-in methods; `Some` runs that method.
    SignIn {
        id: String,
        #[serde(default)]
        method: Option<String>,
    },
    /// Agent versions as known now (API 0.41.0). This and the next three answer with `updates` only and go on
    /// in the background; every change arrives as `EventKind::AgentUpdates`.
    Updates,
    /// Asks every source for its newest version.
    CheckUpdates,
    /// Installs the newest version of one agent, or of every outdated one.
    Update {
        #[serde(default)]
        id: Option<AgentId>,
    },
    /// Removes the installs outside the Harness folder that Harness copies replace, now and after later updates.
    RemoveOldCopies,
}
