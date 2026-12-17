//! OAuth 2.1 authorization server for Gemini's custom MCP apps (Gemini Developer Mode).
//!
//! Gemini registers itself (RFC 7591), sends the user to `/oauth/authorize`, and the user approves with the
//! 8-digit code Harness shows. Every token and code is 32 random bytes; only SHA-256 digests are kept
//! (`<state_dir>/gemini-web.json`). The plain approval code lives in memory only, for the Harness UI.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::oauth_types::{Access, Client, Code, Pending, Refresh, Saved, State};
pub(crate) use super::oauth_types::{Approved, AuthorizeRequest, Opened, Tokens};
use super::secret::{approval_code, same, same_resource};
pub(crate) use super::secret::{digest, now_ms, random_token, redirect_ok};

pub(crate) use super::oauth_types::SCOPE;
use super::oauth_types::{
    ACCESS_TTL_MS, APPROVAL_TTL_MS, CODE_TTL_MS, FILE, MAX_ATTEMPTS, MAX_CLIENTS, MAX_FAILED_TOTAL,
    MAX_PENDING, REFRESH_IDLE_MS,
};

pub(crate) struct OAuth {
    path: PathBuf,
    state: Mutex<State>,
}

impl OAuth {
    pub(crate) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let saved = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            path,
            state: Mutex::new(State {
                saved,
                ..State::default()
            }),
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = now_ms();
        state
            .pending
            .retain(|p| now.saturating_sub(p.created_ms) < APPROVAL_TTL_MS);
        state.codes.retain(|c| c.expires_ms > now);
        f(&mut state)
    }

    fn save(&self, saved: &mut Saved) {
        let now = now_ms();
        saved.access.retain(|a| a.expires_ms > now);
        saved
            .refresh
            .retain(|r| now.saturating_sub(r.last_used_ms) < REFRESH_IDLE_MS);
        let Ok(text) = serde_json::to_vec_pretty(saved) else {
            return;
        };
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = self.path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }

    /// RFC 7591 registration; returns `(client_id, client_secret)` (`None` secret for a public client).
    pub(crate) fn register(
        &self,
        redirect_uris: &[String],
        name: &str,
        auth_method: Option<&str>,
    ) -> Result<(String, Option<String>), String> {
        if redirect_uris.is_empty() || !redirect_uris.iter().all(|u| redirect_ok(u)) {
            return Err("redirect_uris must be ChatGPT's or Gemini's app callbacks".into());
        }
        let public = match auth_method.unwrap_or("client_secret_post") {
            "client_secret_post" => false,
            "none" => true,
            other => {
                return Err(format!(
                    "token_endpoint_auth_method {other} is not supported"
                ))
            }
        };
        let id = random_token();
        let secret = (!public).then(random_token);
        self.with(|state| {
            if state.saved.clients.len() >= MAX_CLIENTS {
                let refreshed: Vec<String> = state
                    .saved
                    .refresh
                    .iter()
                    .map(|r| r.client_id.clone())
                    .collect();
                let drop = state
                    .saved
                    .clients
                    .iter()
                    .position(|c| !refreshed.contains(&c.id))
                    .unwrap_or(0);
                state.saved.clients.remove(drop);
            }
            state.saved.clients.push(Client {
                id: id.clone(),
                secret_hash: secret.as_deref().map(digest),
                redirect_uris: redirect_uris.to_vec(),
                name: name.chars().take(80).collect(),
                created_ms: now_ms(),
            });
            self.save(&mut state.saved);
        });
        Ok((id, secret))
    }

    /// Opens an approval request; the caller shows the approval page for `request_id`.
    pub(crate) fn authorize(
        &self,
        req: &AuthorizeRequest<'_>,
        expected_resource: &str,
    ) -> Result<Opened, String> {
        if req.method != "S256" || req.challenge.len() < 43 {
            return Err("PKCE with code_challenge_method=S256 is required".into());
        }
        if req
            .scope
            .is_some_and(|s| s.split(' ').any(|s| !s.is_empty() && s != SCOPE))
        {
            return Err("unknown scope".into());
        }
        if req
            .resource
            .is_some_and(|r| !same_resource(r, expected_resource))
        {
            return Err("unknown resource".into());
        }
        self.with(|state| {
            if state.failed_total >= MAX_FAILED_TOTAL {
                return Err(
                    "approvals are locked after too many wrong codes; restart Harness".into(),
                );
            }
            let client = state
                .saved
                .clients
                .iter()
                .find(|c| c.id == req.client_id)
                .ok_or("unknown client")?;
            if !client.redirect_uris.iter().any(|u| u == req.redirect_uri) {
                return Err("redirect_uri was not registered".into());
            }
            if state.pending.len() >= MAX_PENDING {
                return Err("too many sign-ins are waiting; try again in a few minutes".into());
            }
            let id = random_token();
            state.pending.push(Pending {
                id: id.clone(),
                client_id: req.client_id.to_owned(),
                redirect_uri: req.redirect_uri.to_owned(),
                challenge: req.challenge.to_owned(),
                state: req.state.map(str::to_owned),
                resource: expected_resource.to_owned(),
                code: approval_code(),
                created_ms: now_ms(),
                attempts: 0,
            });
            Ok(Opened { request_id: id })
        })
    }

    /// Checks the code typed on the approval page (digits only are compared).
    pub(crate) fn approve(&self, request_id: &str, typed: &str) -> Approved {
        let typed: String = typed.chars().filter(char::is_ascii_digit).collect();
        self.with(|state| {
            if state.failed_total >= MAX_FAILED_TOTAL {
                return Approved::Closed("Approvals are locked; restart Harness.".into());
            }
            let Some(at) = state.pending.iter().position(|p| p.id == request_id) else {
                return Approved::Closed(
                    "This sign-in expired. Start again from the AI app.".into(),
                );
            };
            if !same(&state.pending[at].code, &typed) {
                state.failed_total += 1;
                state.pending[at].attempts += 1;
                if state.pending[at].attempts >= MAX_ATTEMPTS {
                    state.pending.remove(at);
                    return Approved::Closed(
                        "Too many wrong codes. Start again from the AI app.".into(),
                    );
                }
                return Approved::Retry("Wrong code. Check the code in Harness.".into());
            }
            let p = state.pending.remove(at);
            let code = random_token();
            state.codes.push(Code {
                hash: digest(&code),
                client_id: p.client_id,
                redirect_uri: p.redirect_uri.clone(),
                challenge: p.challenge,
                resource: p.resource,
                expires_ms: now_ms() + CODE_TTL_MS,
            });
            let mut url = format!(
                "{}{}code={code}",
                p.redirect_uri,
                if p.redirect_uri.contains('?') {
                    '&'
                } else {
                    '?'
                }
            );
            if let Some(s) = p.state {
                url.push_str("&state=");
                url.push_str(&super::form::encode(&s));
            }
            Approved::Redirect(url)
        })
    }

    fn client_ok(state: &State, client_id: &str, secret: Option<&str>) -> bool {
        state.saved.clients.iter().any(|c| {
            c.id == client_id
                && match (&c.secret_hash, secret) {
                    (None, _) => true,
                    (Some(hash), Some(secret)) => same(hash, &digest(secret)),
                    (Some(_), None) => false,
                }
        })
    }

    fn issue(
        state: &mut State,
        client_id: &str,
        resource: &str,
        refresh: Option<String>,
    ) -> Tokens {
        let access = random_token();
        state.saved.access.push(Access {
            hash: digest(&access),
            client_id: client_id.to_owned(),
            expires_ms: now_ms() + ACCESS_TTL_MS,
        });
        let refresh = refresh.unwrap_or_else(|| {
            let token = random_token();
            state.saved.refresh.push(Refresh {
                hash: digest(&token),
                client_id: client_id.to_owned(),
                resource: resource.to_owned(),
                last_used_ms: now_ms(),
            });
            token
        });
        Tokens {
            access,
            refresh,
            expires_in: ACCESS_TTL_MS / 1000,
        }
    }

    /// `grant_type=authorization_code`. Errors are OAuth error codes.
    pub(crate) fn exchange(
        &self,
        client_id: &str,
        secret: Option<&str>,
        code: &str,
        verifier: &str,
        redirect_uri: Option<&str>,
    ) -> Result<Tokens, &'static str> {
        self.with(|state| {
            if !Self::client_ok(state, client_id, secret) {
                return Err("invalid_client");
            }
            let hash = digest(code);
            let at = state
                .codes
                .iter()
                .position(|c| same(&c.hash, &hash))
                .ok_or("invalid_grant")?;
            let c = state.codes.remove(at);
            if c.client_id != client_id
                || redirect_uri.is_some_and(|u| u != c.redirect_uri)
                || !same(&digest(verifier), &c.challenge)
            {
                return Err("invalid_grant");
            }
            let tokens = Self::issue(state, client_id, &c.resource, None);
            self.save(&mut state.saved);
            Ok(tokens)
        })
    }

    /// `grant_type=refresh_token`: a new access token, the same refresh token.
    pub(crate) fn refresh(
        &self,
        client_id: &str,
        secret: Option<&str>,
        token: &str,
    ) -> Result<Tokens, &'static str> {
        self.with(|state| {
            if !Self::client_ok(state, client_id, secret) {
                return Err("invalid_client");
            }
            let hash = digest(token);
            let now = now_ms();
            let r = state
                .saved
                .refresh
                .iter_mut()
                .find(|r| same(&r.hash, &hash) && r.client_id == client_id)
                .filter(|r| now.saturating_sub(r.last_used_ms) < REFRESH_IDLE_MS)
                .ok_or("invalid_grant")?;
            r.last_used_ms = now;
            let resource = r.resource.clone();
            let tokens = Self::issue(state, client_id, &resource, Some(token.to_owned()));
            self.save(&mut state.saved);
            Ok(tokens)
        })
    }

    /// The app (`ChatGPT` / `Gemini`) of a live access token, `None` for any other token.
    pub(crate) fn verify(&self, access: &str) -> Option<&'static str> {
        let hash = digest(access);
        let now = now_ms();
        self.with(|state| {
            let saved = &state.saved;
            let token = saved
                .access
                .iter()
                .find(|a| a.expires_ms > now && same(&a.hash, &hash))?;
            let client = saved.clients.iter().find(|c| c.id == token.client_id);
            let uri = client.and_then(|c| c.redirect_uris.first());
            Some(uri.map_or("Web AI app", |u| super::secret::app_name(u)))
        })
    }

    /// RFC 7009: drops a refresh or access token (unknown tokens are fine).
    pub(crate) fn revoke(&self, token: &str) {
        let hash = digest(token);
        self.with(|state| {
            let refresh_client = state
                .saved
                .refresh
                .iter()
                .find(|r| r.hash == hash)
                .map(|r| r.client_id.clone());
            state.saved.refresh.retain(|r| r.hash != hash);
            state.saved.access.retain(|a| a.hash != hash);
            if let Some(client) = refresh_client {
                state.saved.access.retain(|a| a.client_id != client);
            }
            self.save(&mut state.saved);
        });
    }

    /// Forgets every client and token (Gemini has to connect again).
    pub(crate) fn revoke_all(&self) {
        self.with(|state| {
            state.saved = Saved::default();
            state.pending.clear();
            state.codes.clear();
            self.save(&mut state.saved);
        });
    }

    /// The code to show in Harness for the newest waiting sign-in, its expiry and the asking app.
    pub(crate) fn pending_code(&self) -> Option<(String, u64, &'static str)> {
        self.with(|state| {
            state.pending.last().map(|p| {
                let app = super::secret::app_name(&p.redirect_uri);
                (p.code.clone(), p.created_ms + APPROVAL_TTL_MS, app)
            })
        })
    }

    /// Clients that hold a refresh token (connected web AI apps).
    pub(crate) fn connected(&self) -> usize {
        self.with(|state| {
            let mut ids: Vec<&str> = state
                .saved
                .refresh
                .iter()
                .map(|r| r.client_id.as_str())
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids.len()
        })
    }

    pub(crate) fn locked(&self) -> bool {
        self.with(|state| state.failed_total >= MAX_FAILED_TOTAL)
    }
}
