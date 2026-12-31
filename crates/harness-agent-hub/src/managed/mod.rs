//! Agents Harness keeps up to date itself (`docs/plans/acp-updates.md`, Settings > Agent updates).
//!
//! Owner: this module owns `<home>/tools/acp/<program>/<version>/` (one working copy per agent), its
//! `state.json`, the daily check and the removal of older installs of the same agents. Every program lookup
//! asks [`program`] first, so all of Harness runs the owned copy. A version becomes current only after it has
//! answered ACP `initialize`; processes of the earlier version finish their turns before they are stopped.
//! Agents from the Agent store are updated through [`crate::agent_store`], which owns their files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use harness_core_api::agent_store::{AgentUpdate, AgentUpdateState, AgentUpdates, OldAgentCopy};
use harness_core_api::{AgentId, EventKind, StoreSource};

use crate::agents::{find_on_path, resolve_program, AgentSpec};
use crate::hub::HubCtx;
use crate::setup::{KnownCli, KNOWN_CLIS};

mod install;
mod old;
mod run;
mod state;
pub(crate) mod version;

pub(crate) use install::answers;
pub(crate) use run::{install_newest, run, track};
pub(crate) use state::program;

/// What an update is doing right now.
#[derive(Debug, Clone)]
enum Note {
    Working(String),
    Waiting,
    Failed(String),
}

#[derive(Default)]
struct Book {
    saved: state::Saved,
    notes: BTreeMap<AgentId, Note>,
    checking: bool,
    error: Option<String>,
    old: Vec<old::Old>,
    old_error: Option<String>,
    /// Version of an `agy` outside Harness, by path (asking it means starting it).
    agy_versions: BTreeMap<PathBuf, String>,
}

/// Versions and running updates of one hub.
pub(crate) struct Managed {
    root: PathBuf,
    book: Mutex<Book>,
    check: tokio::sync::Mutex<()>,
    /// Held while a list is built and sent, so an earlier list never arrives after a later one.
    announce: tokio::sync::Mutex<()>,
}

impl Managed {
    /// Reads the state of `<home>/tools/acp` and makes its copies the ones Harness runs.
    pub(crate) fn load(home: &Path) -> Self {
        let root = home.join("tools").join("acp");
        let saved = state::load(&root);
        state::publish(&root, &saved);
        Self {
            root,
            book: Mutex::new(Book {
                saved,
                ..Book::default()
            }),
            check: tokio::sync::Mutex::new(()),
            announce: tokio::sync::Mutex::new(()),
        }
    }

    fn with<T>(&self, change: impl FnOnce(&mut Book) -> T) -> T {
        let mut book = self
            .book
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        change(&mut book)
    }

    /// Changes the saved state and writes it.
    fn save(&self, change: impl FnOnce(&mut state::Saved)) {
        let result = self.with(|book| {
            change(&mut book.saved);
            state::save(&self.root, &book.saved)
        });
        if let Err(error) = result {
            tracing::warn!(%error, "agent update state not written");
        }
    }

    fn places(&self) -> old::Places {
        old::Places::of_user(self.root.parent().unwrap_or(&self.root).to_path_buf())
    }

    /// Installs outside the owned folder of every agent that has a working owned copy.
    fn find_old(&self) -> Vec<old::Old> {
        let places = self.places();
        let owned = self.with(|book| book.saved.owned.clone());
        KNOWN_CLIS
            .iter()
            .filter(|known| owned.contains_key(known.program))
            .flat_map(|known| old::find(known, &places))
            .collect()
    }
}

/// Whether Harness can keep `known` up to date itself.
pub(crate) fn can_own(known: &KnownCli) -> bool {
    known.package.is_some() || known.program == "agy"
}

enum Kind {
    Owned(&'static KnownCli, AgentSpec),
    Store,
    /// Runs from a path or command the user chose.
    Manual,
}

/// One agent of the update list.
struct Target {
    id: AgentId,
    name: String,
    kind: Kind,
    /// The agent (or the CLI its adapter belongs to) is on this computer.
    present: bool,
    installed: Option<String>,
    place: Option<PathBuf>,
}

impl Target {
    fn source(&self) -> String {
        match &self.kind {
            Kind::Owned(known, _) => known.package.map_or_else(
                || "Google's agy releases".to_owned(),
                |package| format!("npm, {package}"),
            ),
            Kind::Store => "ACP Registry".to_owned(),
            Kind::Manual => String::new(),
        }
    }
}

/// The built-in agents and the store's, once each (accounts share the program of their agent).
async fn targets(ctx: &HubCtx) -> Vec<Target> {
    let live = ctx.live();
    let mut list = Vec::new();
    for known in KNOWN_CLIS {
        let Some(spec) = live.config.agents.iter().find(|spec| {
            crate::setup::known_cli(&spec.program).is_some_and(|k| k.program == known.program)
        }) else {
            continue;
        };
        let chosen = Path::new(&spec.program).components().count() > 1;
        let target = Target {
            id: spec.id.clone(),
            name: spec.display_name.clone(),
            kind: Kind::Manual,
            present: true,
            installed: None,
            place: resolve_program(&spec.program),
        };
        if chosen || !can_own(known) {
            // 用户没装、Harness 也不会装的 CLI（command-code）不列出来。
            if target.place.is_some() {
                list.push(target);
            }
            continue;
        }
        let owned = ctx
            .managed
            .with(|book| book.saved.owned.get(known.program).cloned());
        let installed = match owned {
            Some(owned) => Some(owned.version),
            None => outside_version(ctx, known).await,
        };
        list.push(Target {
            present: target.place.is_some() || resolve_program(known.cli).is_some(),
            kind: Kind::Owned(known, spec.clone()),
            installed,
            ..target
        });
    }
    for agent in crate::agent_store::installed_agents(&ctx.config.home).await {
        list.push(Target {
            id: AgentId::new(agent.id),
            name: agent.name,
            kind: match agent.source {
                StoreSource::Registry => Kind::Store,
                StoreSource::Custom => Kind::Manual,
            },
            present: true,
            installed: Some(agent.version).filter(|v| !v.is_empty()),
            place: Some(PathBuf::from(agent.program)),
        });
    }
    list
}

/// Version of the copy a launch would find on PATH.
async fn outside_version(ctx: &HubCtx, known: &KnownCli) -> Option<String> {
    if known.package.is_some() {
        return old::find(known, &ctx.managed.places())
            .into_iter()
            .find_map(|old| old.version);
    }
    let path = find_on_path(known.program)?;
    if let Some(version) = ctx
        .managed
        .with(|book| book.agy_versions.get(&path).cloned())
    {
        return Some(version);
    }
    let version = crate::agy_profile::version_of(&path).await;
    if version.is_empty() {
        return None;
    }
    ctx.managed
        .with(|book| book.agy_versions.insert(path, version.clone()));
    Some(version)
}

fn outdated(target: &Target, latest: Option<&String>) -> bool {
    match (&target.installed, latest) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(installed), Some(latest)) => version::outdated(installed, latest),
    }
}

fn view(target: &Target, book: &Book) -> AgentUpdate {
    let latest = book.saved.latest.get(target.id.as_str());
    let (state, detail) = match (book.notes.get(&target.id), &target.kind) {
        (Some(Note::Working(line)), _) => (AgentUpdateState::Working, Some(line.clone())),
        (Some(Note::Waiting), _) => (AgentUpdateState::Waiting, None),
        (Some(Note::Failed(why)), _) => (AgentUpdateState::Failed, Some(why.clone())),
        (None, Kind::Manual) => (AgentUpdateState::Manual, None),
        _ if !target.present => (AgentUpdateState::NotInstalled, None),
        _ if latest.is_none() => (AgentUpdateState::Unchecked, None),
        _ if outdated(target, latest) => (AgentUpdateState::Available, None),
        _ => (AgentUpdateState::UpToDate, None),
    };
    AgentUpdate {
        id: target.id.clone(),
        name: target.name.clone(),
        installed: target.installed.clone(),
        latest: latest.cloned(),
        state,
        detail,
        place: target.place.as_ref().map(|p| p.display().to_string()),
        source: target.source(),
    }
}

/// The list as it is now.
async fn snapshot(ctx: &HubCtx) -> AgentUpdates {
    let targets = targets(ctx).await;
    let name = |program: &str| {
        targets
            .iter()
            .find(|t| matches!(&t.kind, Kind::Owned(known, _) if known.program == program))
            .map_or_else(|| program.to_owned(), |t| t.name.clone())
    };
    ctx.managed.with(|book| AgentUpdates {
        automatic: ctx.config.auto_update.on(),
        checking: book.checking,
        last_check: Some(book.saved.last_check).filter(|at| *at > 0),
        error: book.error.clone(),
        agents: targets.iter().map(|t| view(t, book)).collect(),
        old: book
            .old
            .iter()
            .filter(|old| !old.ours)
            .map(|old| OldAgentCopy {
                name: name(old.program),
                version: old.version.clone(),
                place: old.place().display().to_string(),
            })
            .collect(),
        remove_old: book.saved.remove_old,
        old_error: book.old_error.clone(),
    })
}

async fn announce(ctx: &HubCtx) {
    let _in_order = ctx.managed.announce.lock().await;
    let updates = Box::new(snapshot(ctx).await);
    ctx.events.emit(None, EventKind::AgentUpdates { updates });
}

#[cfg(test)]
mod tests;
