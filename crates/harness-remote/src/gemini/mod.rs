//! Gemini Web: lets the user's Gemini app (gemini.google.com, Developer Mode custom MCP app) work in one
//! Harness project over the remote server's public host. Plan: local `docs/plans/gemini-web.md`.
//!
//! Off until the user switches it on in Settings → Remote. Gemini signs in with OAuth ([`oauth`]); the user
//! approves with the 8-digit code Harness shows. Risky commands wait for the user's approval in Harness
//! ([`guard`]); the call itself never blocks (Gemini gives up after about 60 s).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

use serde::Serialize;
use tokio::sync::watch;

mod agents;
mod approve;
mod bound;
mod files;
pub(crate) mod form;
mod guard;
mod jobs;
mod log;
pub(crate) mod mcp;
mod memory;
pub(crate) mod oauth;
mod oauth_types;
pub(crate) mod page;
mod record;
mod secret;
mod session;
mod tools;

#[cfg(test)]
mod tests;

pub(crate) use oauth::OAuth;

const APPROVAL_TTL_MS: u64 = 10 * 60_000;
const MAX_APPROVALS: usize = 5;
const ACTIVITY_MAX: usize = 30;

/// A command waiting for the user's decision in Harness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandApproval {
    pub id: String,
    /// Identifies the exact action and folder ([`approve::key`]); `command` is only what the user reads.
    #[serde(skip)]
    pub(crate) key: String,
    pub command: String,
    pub reason: String,
    /// The user allowed it; Gemini's next identical `run_command` runs it once.
    pub approved: bool,
    pub created_ms: u64,
}

/// One tool call Gemini made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeminiCall {
    pub at_ms: u64,
    pub tool: String,
    pub title: String,
    pub ok: bool,
}

/// The chat the user has open in Harness; the web apps work in its folder and can read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatFocus {
    pub session: String,
    pub title: String,
    pub workspace: PathBuf,
}

/// Everything the Settings card shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeminiStatus {
    pub enabled: bool,
    pub project: Option<String>,
    /// Title of the open Harness chat the project comes from (`None`: the chosen fallback folder).
    pub chat: Option<String>,
    /// `https://<public host>/mcp`, when a public host is set.
    pub mcp_url: Option<String>,
    /// Code for the newest waiting sign-in and when it expires (unix ms).
    pub sign_in_code: Option<String>,
    pub sign_in_expires_ms: u64,
    /// App that asked for the waiting sign-in (`"ChatGPT"` / `"Gemini"`).
    pub sign_in_app: Option<String>,
    pub approvals: Vec<CommandApproval>,
    /// Gemini apps holding a refresh token.
    pub connected: usize,
    /// Too many wrong codes; restart Harness to allow sign-ins again.
    pub locked: bool,
    pub activity: Vec<GeminiCall>,
}

pub(crate) struct Gemini {
    pub(crate) oauth: OAuth,
    /// `<HARNESS_HOME>`.
    home: PathBuf,
    enabled: AtomicBool,
    project: RwLock<Option<PathBuf>>,
    focus: RwLock<Option<ChatFocus>>,
    /// Approval mode (`approve`): `ask`, `acceptEdits` or `readOnly`.
    mode: RwLock<&'static str>,
    approvals: Mutex<Vec<CommandApproval>>,
    /// Where each web conversation works ([`bound`]).
    bindings: Mutex<bound::Bindings>,
    activity: Mutex<Vec<GeminiCall>>,
    changed: watch::Sender<u64>,
    /// `https://<relay>/<device id>/g` while the relay connection is up.
    relay_base: RwLock<Option<String>>,
    /// Marks loopback requests the relay bridge forwards (only this process knows it).
    relay_key: String,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Gemini {
    pub(crate) fn new(state_dir: &std::path::Path) -> Self {
        Self {
            oauth: OAuth::load(state_dir),
            home: state_dir.to_path_buf(),
            enabled: AtomicBool::new(false),
            project: RwLock::new(None),
            focus: RwLock::new(None),
            mode: RwLock::new(approve::ACCEPT_EDITS),
            approvals: Mutex::new(Vec::new()),
            bindings: Mutex::default(),
            activity: Mutex::new(Vec::new()),
            changed: watch::channel(0).0,
            relay_base: RwLock::new(None),
            relay_key: secret::random_token(),
        }
    }

    pub(crate) fn notify(&self) {
        self.changed.send_modify(|n| *n = n.wrapping_add(1));
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub(crate) fn configure(&self, enabled: bool, project: Option<PathBuf>) {
        self.enabled.store(enabled, Ordering::Relaxed);
        if let Ok(mut slot) = self.project.write() {
            *slot = project.filter(|p| p.is_dir());
        }
        self.unbind();
        self.notify();
    }

    /// The relay connection came up (`Some`) or went down (`None`).
    pub(crate) fn set_relay_base(&self, base: Option<String>) {
        if let Ok(mut slot) = self.relay_base.write() {
            *slot = base;
        }
        self.notify();
    }

    fn relay_base(&self) -> Option<String> {
        self.relay_base.read().ok().and_then(|b| b.clone())
    }

    pub(crate) fn relay_key(&self) -> &str {
        &self.relay_key
    }

    /// Base URL for a request the relay bridge marked with [`Self::relay_key`].
    pub(crate) fn relay_base_for(&self, key: &str) -> Option<String> {
        secret::same(key, &self.relay_key)
            .then(|| self.relay_base())
            .flatten()
    }

    /// The approval mode chosen on the card.
    pub(crate) fn set_mode(&self, mode: &str) {
        if let Ok(mut slot) = self.mode.write() {
            *slot = approve::normalize(mode);
        }
        self.notify();
    }

    pub(crate) fn mode(&self) -> &'static str {
        self.mode.read().map_or(approve::ACCEPT_EDITS, |m| *m)
    }

    /// The user opened another chat in Harness.
    pub(crate) fn set_focus(&self, focus: Option<ChatFocus>) {
        if let Ok(mut slot) = self.focus.write() {
            *slot = focus;
        }
        self.notify();
    }

    /// The open chat, when its folder exists.
    pub(crate) fn focus(&self) -> Option<ChatFocus> {
        self.focus
            .read()
            .ok()
            .and_then(|f| f.clone())
            .filter(|f| f.workspace.is_dir())
    }

    /// Where a new conversation works: the open chat's folder, else the folder chosen on the card.
    pub(crate) fn project(&self) -> Option<PathBuf> {
        self.focus()
            .map(|f| f.workspace)
            .or_else(|| self.project.read().ok().and_then(|p| p.clone()))
    }

    pub(crate) fn status(&self, public_host: Option<&str>) -> GeminiStatus {
        let code = self.oauth.pending_code();
        let now = oauth::now_ms();
        let mut approvals = lock(&self.approvals);
        approvals.retain(|a| now.saturating_sub(a.created_ms) < APPROVAL_TTL_MS);
        GeminiStatus {
            enabled: self.enabled(),
            project: self.project().map(|p| p.to_string_lossy().into_owned()),
            chat: self.focus().map(|f| f.title),
            mcp_url: self
                .relay_base()
                .map(|b| format!("{b}/mcp"))
                .or_else(|| public_host.map(|h| format!("https://{h}/mcp"))),
            sign_in_expires_ms: code.as_ref().map_or(0, |c| c.1),
            sign_in_app: code.as_ref().map(|c| c.2.to_owned()),
            sign_in_code: code.map(|c| c.0),
            approvals: approvals.clone(),
            connected: self.oauth.connected(),
            locked: self.oauth.locked(),
            activity: lock(&self.activity).iter().rev().cloned().collect(),
        }
    }

    /// The user's answer to a waiting command.
    pub(crate) fn decide(&self, id: &str, allow: bool) {
        let mut approvals = lock(&self.approvals);
        if allow {
            if let Some(a) = approvals.iter_mut().find(|a| a.id == id) {
                a.approved = true;
            }
        } else {
            approvals.retain(|a| a.id != id);
        }
        drop(approvals);
        self.notify();
    }

    /// `Some(true)`: approved, run it now (consumed). `Some(false)`: still waiting. `None`: not asked yet.
    fn take_approval(&self, key: &str) -> Option<bool> {
        let mut approvals = lock(&self.approvals);
        let now = oauth::now_ms();
        approvals.retain(|a| now.saturating_sub(a.created_ms) < APPROVAL_TTL_MS);
        let at = approvals.iter().position(|a| a.key == key)?;
        if approvals[at].approved {
            approvals.remove(at);
            Some(true)
        } else {
            Some(false)
        }
    }

    fn ask_approval(&self, key: &str, command: &str, reason: &str) {
        let mut approvals = lock(&self.approvals);
        if approvals.len() >= MAX_APPROVALS {
            approvals.remove(0);
        }
        approvals.push(CommandApproval {
            id: oauth::random_token(),
            key: key.to_owned(),
            command: command.to_owned(),
            reason: reason.to_owned(),
            approved: false,
            created_ms: oauth::now_ms(),
        });
        drop(approvals);
        self.notify();
    }

    fn record(&self, tool: &str, title: String, ok: bool) {
        let mut activity = lock(&self.activity);
        if activity.len() >= ACTIVITY_MAX {
            activity.remove(0);
        }
        activity.push(GeminiCall {
            at_ms: oauth::now_ms(),
            tool: tool.to_owned(),
            title,
            ok,
        });
        drop(activity);
        self.notify();
    }

    pub(crate) fn revoke_all(&self) -> std::io::Result<()> {
        let saved = self.oauth.revoke_all();
        self.unbind();
        lock(&self.approvals).clear();
        self.notify();
        saved
    }
}
