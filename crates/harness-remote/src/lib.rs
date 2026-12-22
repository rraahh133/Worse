//! Remote phone access to a running Harness desktop.
//!
//! The desktop app owns the hub; this crate is a second *consumer* of [`HarnessCore`]: it serves a
//! loopback-only HTTP/WebSocket bridge so a phone (through a Cloudflare tunnel) can list sessions,
//! drive turns and answer permissions.
//!
//! Security model (spec `phase-12-remote-phone.md` §3.4): every route except the static shell,
//! `/healthz` and `/api/v1/pair` needs a device token; the token travels as the
//! `harness_remote` cookie (or `Authorization: Bearer`); comparison is constant time; failed
//! pair/auth attempts are rate limited per IP; `Host` and `Origin` are checked; JSON request bodies
//! are capped at 1 MB (16 MB for `/api/v1/rpc`, 25 MB for `/api/v1/upload`); the `/api/v1/rpc` method
//! allowlist never exposes `shutdown`, imports, archives or file writes. Tokens, pair codes and pair
//! links are never logged.

#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, RwLock};

use harness_core_api::{HarnessCore, API_VERSION};
use tokio::net::TcpListener;
use tokio::sync::{watch, Mutex};
use tokio::task::JoinHandle;

mod auth;
mod gemini;
mod http;
mod private_file;
mod random;
mod relay;
mod rpc;
mod ws;

#[cfg(test)]
mod tests;

pub use gemini::{ChatFocus, CommandApproval, GeminiCall, GeminiStatus};
pub use harness_core_api::API_VERSION as REMOTE_API_VERSION;
pub use relay::{RelayHandle, RelayIdentity, RelayStatus};

/// Server configuration, built by the desktop from `RemoteSettings`.
#[derive(Debug, Clone)]
pub struct RemoteConfig {
    /// TCP port on `127.0.0.1` (default 7878). Never bound on another address.
    pub port: u16,
    /// `<HARNESS_HOME>`; paired devices live in `state_dir/remote.json`.
    pub state_dir: PathBuf,
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            port: 7878,
            state_dir: PathBuf::new(),
        }
    }
}

pub trait SettingsView: Send + Sync {
    fn overview(&self) -> serde_json::Value;
    fn page(&self, page: &str) -> serde_json::Value;

    /// Writes one allowlisted setting (`general.showReasoning`, …) from a phone row.
    ///
    /// # Errors
    /// The path is not editable from a phone or the value does not fit the setting.
    fn set(&self, path: &str, value: &serde_json::Value) -> Result<(), String> {
        let _ = (path, value);
        Err("settings cannot be changed from a phone here".to_owned())
    }

    /// Plan limits of the signed-in accounts (`[{id, label, plan, sessionUsed, …}]`).
    fn limits(&self) -> serde_json::Value {
        serde_json::Value::Array(Vec::new())
    }

    /// Orchestra limits and routing for the phone's Orchestra tab: settings `orchestra.*` plus the decision
    /// model (`{maxConcurrent, nestedSubagents, …, decision: {provider, model, delegation, providers}}`).
    /// Never carries a key.
    fn orchestra(&self) -> serde_json::Value {
        serde_json::Value::Object(serde_json::Map::new())
    }

    /// Changes the decision model (`{provider?, model?, delegation?}`).
    ///
    /// # Errors
    /// Unknown provider, a bad value, or the file could not be written.
    fn set_decision(&self, value: &serde_json::Value) -> Result<(), String> {
        let _ = value;
        Err("the decision model cannot be changed from a phone here".to_owned())
    }

    /// Desktop actions without a hub owner: `refresh_limits`, `redeem_codex_reset`.
    ///
    /// # Errors
    /// The action is not available on this desktop.
    fn action(&self, name: &str) -> Result<serde_json::Value, String> {
        Err(format!("{name} is not available on this desktop"))
    }
}

/// One paired device, as shown in Settings.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub created_ms: u64,
    pub last_seen_ms: u64,
    /// True while the device has an event connection open (direct WebSocket or through the relay).
    pub online: bool,
}

/// Device type shown in Settings, derived from the stored name (the web client names itself
/// `<OS> · <browser>` from its user agent; QR pairing defaults to `Phone`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Phone,
    Desktop,
    Unknown,
}

impl DeviceInfo {
    /// Phone / desktop from the recorded name (an unnamed device is shown as "Phone", so it is
    /// one); `Unknown` when the name says neither.
    #[must_use]
    pub fn kind(&self) -> DeviceKind {
        let name = self.name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
        if name.is_empty()
            || has(&[
                "phone", "android", "ios", "ipad", "pixel", "galaxy", "mobile",
            ])
        {
            DeviceKind::Phone
        } else if has(&[
            "windows", "macos", "mac os", "linux", "desktop", "laptop", "macbook",
        ]) {
            DeviceKind::Desktop
        } else {
            DeviceKind::Unknown
        }
    }
}

/// A single-use pair offer: a long random token (for the QR / link) plus a short typed code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairOffer {
    /// 64 hex chars.
    pub token: String,
    /// 8 chars of `A-Z2-9`.
    pub code: String,
    /// Unix milliseconds at which the offer stops working (10 minutes).
    pub expires_ms: u64,
}

/// Handle of a running remote server. Cheap to clone; all clones share the same state.
#[derive(Clone)]
pub struct RemoteHandle {
    inner: Arc<Inner>,
    task: Arc<Mutex<Option<JoinHandle<()>>>>,
}

/// Shared server state.
pub(crate) struct Inner {
    pub(crate) core: Arc<dyn HarnessCore>,
    pub(crate) auth: auth::Auth,
    /// `<HARNESS_HOME>`; phone uploads land in `state_dir/remote-uploads/<yyyymmdd>/`.
    pub(crate) state_dir: PathBuf,
    pub(crate) public_host: RwLock<Option<String>>,
    pub(crate) local_addr: SocketAddr,
    pub(crate) last_seq: AtomicU64,
    /// Flips to `true` on shutdown; every connection selects on it.
    pub(crate) closing: watch::Sender<bool>,
    pub(crate) settings: RwLock<Option<Arc<dyn SettingsView>>>,
    /// Gemini Web custom MCP app (off until Settings switches it on).
    pub(crate) gemini: gemini::Gemini,
}

impl Inner {
    /// Highest `seq` this server has forwarded so far (used by the WS `hello` frame).
    pub(crate) fn seq(&self) -> u64 {
        self.last_seq.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn set_seq(&self, seq: u64) {
        self.last_seq
            .fetch_max(seq, std::sync::atomic::Ordering::Relaxed);
    }

    /// True when `host` is an accepted `Host` header value: the configured public host, or the
    /// loopback forms of this server. Blocks DNS rebinding.
    pub(crate) fn host_allowed(&self, host: &str) -> bool {
        let host = host.trim();
        if host.is_empty() {
            return false;
        }
        if let Ok(public) = self.public_host.read() {
            if let Some(public) = public.as_deref() {
                if host.eq_ignore_ascii_case(public) {
                    return true;
                }
            }
        }
        let port = self.local_addr.port();
        host.eq_ignore_ascii_case(&format!("127.0.0.1:{port}"))
            || host.eq_ignore_ascii_case(&format!("localhost:{port}"))
            || host.eq_ignore_ascii_case(&format!("[::1]:{port}"))
    }

    /// True when a `POST` `Origin` header (if any) belongs to this server.
    pub(crate) fn origin_allowed(&self, origin: &str) -> bool {
        let Some(rest) = origin
            .strip_prefix("https://")
            .or_else(|| origin.strip_prefix("http://"))
        else {
            return false;
        };
        self.host_allowed(rest)
    }

    pub(crate) fn closing_rx(&self) -> watch::Receiver<bool> {
        self.closing.subscribe()
    }
}

impl RemoteHandle {
    /// Binds `127.0.0.1:<port>` and spawns the server. Returns once the socket is bound.
    ///
    /// # Errors
    ///
    /// The bind error of the loopback socket (port taken, permission denied).
    pub async fn start(cfg: RemoteConfig, core: Arc<dyn HarnessCore>) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, cfg.port)).await?;
        let local_addr = listener.local_addr()?;
        let (closing, _) = watch::channel(false);
        let inner = Arc::new(Inner {
            core,
            auth: auth::Auth::load(&cfg.state_dir),
            state_dir: cfg.state_dir.clone(),
            public_host: RwLock::new(None),
            local_addr,
            last_seq: AtomicU64::new(0),
            closing,
            settings: RwLock::new(None),
            gemini: gemini::Gemini::new(&cfg.state_dir),
        });
        let accept = Arc::clone(&inner);
        let task = tokio::spawn(async move { http::accept_loop(accept, listener).await });
        Ok(Self {
            inner,
            task: Arc::new(Mutex::new(Some(task))),
        })
    }

    pub fn set_settings_view(&self, view: Arc<dyn SettingsView>) {
        if let Ok(mut slot) = self.inner.settings.write() {
            *slot = Some(view);
        }
    }

    /// The bound loopback address (port 0 in the config resolves here).
    #[must_use]
    pub fn local_addr(&self) -> SocketAddr {
        self.inner.local_addr
    }

    /// Sets the tunnel host name (e.g. `harness.example.com`); `None` allows loopback hosts only.
    pub fn set_public_host(&self, host: Option<String>) {
        let mut slot = self
            .inner
            .public_host
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = host
            .map(|host| host.trim().to_owned())
            .filter(|host| !host.is_empty());
    }

    /// Creates a single-use pair offer (10 minutes) for a device name.
    #[must_use]
    pub fn new_pair_offer(&self, device_name: &str) -> PairOffer {
        self.inner.auth.new_offer(device_name)
    }

    /// Paired devices, oldest first.
    #[must_use]
    pub fn devices(&self) -> Vec<DeviceInfo> {
        self.inner.auth.devices()
    }

    /// Removes a device and closes its WebSocket connections.
    ///
    /// # Errors
    /// `remote.json` could not be written: the device is out now, but would be back after a restart unless a
    /// later write works (tried again on its own).
    pub fn revoke(&self, id: &str) -> io::Result<()> {
        self.inner.auth.revoke(id)
    }

    /// Stops the listener and closes every connection.
    pub async fn shutdown(&self) {
        let _ = self.inner.closing.send(true);
        if let Some(task) = self.task.lock().await.take() {
            task.abort();
        }
    }

    /// Switches Gemini Web on/off and sets its project folder (must exist).
    pub fn set_gemini(&self, enabled: bool, project: Option<PathBuf>) {
        self.inner.gemini.configure(enabled, project);
    }

    /// The chat open in Harness: the web AI apps work in its folder and can read it.
    pub fn set_gemini_focus(&self, focus: Option<ChatFocus>) {
        self.inner.gemini.set_focus(focus);
    }

    /// Approval mode of the web AI apps: `ask`, `acceptEdits` or `readOnly`.
    pub fn set_gemini_mode(&self, mode: &str) {
        self.inner.gemini.set_mode(mode);
    }

    /// What the Gemini Web card shows.
    #[must_use]
    pub fn gemini_status(&self) -> GeminiStatus {
        let host = self.inner.public_host.read().ok().and_then(|h| h.clone());
        self.inner.gemini.status(host.as_deref())
    }

    /// Ticks whenever [`Self::gemini_status`] may have changed.
    #[must_use]
    pub fn gemini_changes(&self) -> watch::Receiver<u64> {
        self.inner.gemini.subscribe()
    }

    /// The user's answer to a command waiting for approval.
    pub fn gemini_decide(&self, id: &str, allow: bool) {
        self.inner.gemini.decide(id, allow);
    }

    /// Disconnects every Gemini app (they sign in again with a new code).
    ///
    /// # Errors
    /// As [`Self::revoke`], for `gemini-web.json`.
    pub fn gemini_revoke_all(&self) -> io::Result<()> {
        self.inner.gemini.revoke_all()
    }

    /// `api_version` reported by `/api/v1/status`.
    #[must_use]
    pub fn api_version(&self) -> &'static str {
        API_VERSION
    }
}
