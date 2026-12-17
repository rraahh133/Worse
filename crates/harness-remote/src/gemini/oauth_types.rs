//! What the OAuth server keeps: saved clients and tokens, in-memory sign-ins and codes.

use serde::{Deserialize, Serialize};

pub(crate) const SCOPE: &str = "mcp";
pub(super) const FILE: &str = "gemini-web.json";
pub(super) const ACCESS_TTL_MS: u64 = 3_600_000;
/// Refresh tokens expire after 30 days without use (Google asks servers not to rotate them).
pub(super) const REFRESH_IDLE_MS: u64 = 30 * 24 * 3_600_000;
pub(super) const CODE_TTL_MS: u64 = 5 * 60_000;
pub(super) const APPROVAL_TTL_MS: u64 = 10 * 60_000;
pub(super) const MAX_CLIENTS: usize = 20;
pub(super) const MAX_PENDING: usize = 3;
pub(super) const MAX_ATTEMPTS: u32 = 5;
/// After this many wrong codes no approval works until Harness restarts.
pub(super) const MAX_FAILED_TOTAL: u32 = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Client {
    pub(super) id: String,
    /// `None`: public client (PKCE only).
    pub(super) secret_hash: Option<String>,
    pub(super) redirect_uris: Vec<String>,
    pub(super) name: String,
    pub(super) created_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Refresh {
    pub(super) hash: String,
    pub(super) client_id: String,
    pub(super) resource: String,
    pub(super) last_used_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Access {
    pub(super) hash: String,
    pub(super) client_id: String,
    pub(super) expires_ms: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Saved {
    #[serde(default)]
    pub(super) clients: Vec<Client>,
    #[serde(default)]
    pub(super) refresh: Vec<Refresh>,
    #[serde(default)]
    pub(super) access: Vec<Access>,
}

pub(super) struct Pending {
    pub(super) id: String,
    pub(super) client_id: String,
    pub(super) redirect_uri: String,
    pub(super) challenge: String,
    pub(super) state: Option<String>,
    pub(super) resource: String,
    pub(super) code: String,
    pub(super) created_ms: u64,
    pub(super) attempts: u32,
}

pub(super) struct Code {
    pub(super) hash: String,
    pub(super) client_id: String,
    pub(super) redirect_uri: String,
    pub(super) challenge: String,
    pub(super) resource: String,
    pub(super) expires_ms: u64,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) saved: Saved,
    pub(super) pending: Vec<Pending>,
    pub(super) codes: Vec<Code>,
    pub(super) failed_total: u32,
}

/// What `/oauth/token` returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tokens {
    pub access: String,
    pub refresh: String,
    pub expires_in: u64,
}

/// An `/oauth/authorize` request waiting for its code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Opened {
    pub request_id: String,
}

/// Outcome of a typed approval code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Approved {
    /// 302 target (`redirect_uri?code=…&state=…`).
    Redirect(String),
    /// Wrong code; the form may be shown again.
    Retry(String),
    /// The request is gone (expired, too many tries, locked).
    Closed(String),
}

/// Parameters of `/oauth/authorize`.
pub(crate) struct AuthorizeRequest<'a> {
    pub client_id: &'a str,
    pub redirect_uri: &'a str,
    pub challenge: &'a str,
    pub method: &'a str,
    pub state: Option<&'a str>,
    pub resource: Option<&'a str>,
    pub scope: Option<&'a str>,
}
