//! HTTP side of Gemini Web ([`crate::gemini`]): OAuth metadata, registration, sign-in approval, tokens and
//! the stateless `/mcp` endpoint. Every route answers 404 while the feature is off.

use std::sync::Arc;

use bytes::Bytes;
use http::header::{self, HeaderValue};
use http::{Method, Request, Response, StatusCode};
use hyper::body::Incoming;
use serde_json::{json, Value};

use super::util::{empty, header_str, json_response, read_body};
use super::{Body, MAX_BODY, MAX_RPC_BODY};
use crate::gemini::oauth::{Approved, AuthorizeRequest, SCOPE};
use crate::gemini::{form, mcp, page};
use crate::Inner;

/// Marks a request the relay bridge forwarded (value = `Gemini::relay_key`).
pub(crate) const RELAY_HEADER: &str = "x-harness-relay";

/// `https://<relay>/<id>/g` through the relay, `https://<public host>` through the tunnel, `http://<host>` on
/// loopback (tests).
fn base(inner: &Inner, req: &Request<Incoming>) -> String {
    if let Some(base) =
        header_str(req.headers(), RELAY_HEADER).and_then(|key| inner.gemini.relay_base_for(key))
    {
        return base;
    }
    let host = header_str(req.headers(), header::HOST).unwrap_or_default();
    let public = inner.public_host.read().ok().and_then(|h| h.clone());
    if public.is_some_and(|p| p.eq_ignore_ascii_case(host)) {
        format!("https://{host}")
    } else {
        format!("http://{host}")
    }
}

fn html(code: StatusCode, text: String) -> Response<Body> {
    let mut res = Response::new(Body::from(Bytes::from(text)));
    *res.status_mut() = code;
    let headers = res.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; form-action 'self' https:; frame-ancestors 'none'"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

fn oauth_error(code: StatusCode, error: &str, description: &str) -> Response<Body> {
    let mut res = json_response(
        code,
        &json!({"error": error, "error_description": description}),
    );
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// Paths that belong to Gemini Web.
pub(crate) fn ours(path: &str) -> bool {
    path == "/mcp" || path.starts_with("/oauth/") || path.starts_with("/.well-known/oauth-")
}

/// Answers a Gemini Web path ([`ours`]).
pub(super) async fn route(inner: &Arc<Inner>, req: Request<Incoming>) -> Response<Body> {
    if !inner.gemini.enabled() {
        return empty(StatusCode::NOT_FOUND);
    }
    let path = req.uri().path().to_owned();
    let method = req.method().clone();
    match (method, path.as_str()) {
        (Method::GET, p) if p.starts_with("/.well-known/oauth-protected-resource") => {
            let base = base(inner, &req);
            json_response(
                StatusCode::OK,
                &json!({
                    "resource": format!("{base}/mcp"),
                    "authorization_servers": [base],
                    "scopes_supported": [SCOPE],
                    "bearer_methods_supported": ["header"],
                    "resource_name": "Harness"
                }),
            )
        }
        (Method::GET, p) if p.starts_with("/.well-known/oauth-authorization-server") => {
            let base = base(inner, &req);
            json_response(
                StatusCode::OK,
                &json!({
                    "issuer": base,
                    "authorization_endpoint": format!("{base}/oauth/authorize"),
                    "token_endpoint": format!("{base}/oauth/token"),
                    "registration_endpoint": format!("{base}/oauth/register"),
                    "revocation_endpoint": format!("{base}/oauth/revoke"),
                    "response_types_supported": ["code"],
                    "grant_types_supported": ["authorization_code", "refresh_token"],
                    "code_challenge_methods_supported": ["S256"],
                    "token_endpoint_auth_methods_supported": ["client_secret_post", "none"],
                    "revocation_endpoint_auth_methods_supported": ["client_secret_post", "none"],
                    "scopes_supported": [SCOPE]
                }),
            )
        }
        (Method::POST, "/oauth/register") => register(inner, req).await,
        (Method::GET, "/oauth/authorize") => authorize(inner, &req),
        (Method::POST, "/oauth/approve") => approve(inner, req).await,
        (Method::POST, "/oauth/token") => token(inner, req).await,
        (Method::POST, "/oauth/revoke") => {
            let fields = form::parse(&String::from_utf8_lossy(
                &read_body(req, MAX_BODY).await.unwrap_or_default(),
            ));
            if let Some(t) = fields.get("token") {
                inner.gemini.oauth.revoke(t);
                inner.gemini.notify();
            }
            empty(StatusCode::OK)
        }
        (Method::POST, "/mcp") => mcp_post(inner, req).await,
        (_, "/mcp") => {
            let mut res = empty(StatusCode::METHOD_NOT_ALLOWED);
            res.headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("POST"));
            res
        }
        _ => empty(StatusCode::NOT_FOUND),
    }
}

async fn register(inner: &Arc<Inner>, req: Request<Incoming>) -> Response<Body> {
    let Some(body) = read_body(req, MAX_BODY).await else {
        return oauth_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "invalid_client_metadata",
            "body too large",
        );
    };
    let meta: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let uris: Vec<String> = meta
        .get("redirect_uris")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let name = meta
        .get("client_name")
        .and_then(Value::as_str)
        .unwrap_or("AI app");
    let method = meta
        .get("token_endpoint_auth_method")
        .and_then(Value::as_str);
    match inner.gemini.oauth.register(&uris, name, method) {
        Ok((id, secret)) => {
            let mut out = json!({
                "client_id": id,
                "client_id_issued_at": crate::gemini::oauth::now_ms() / 1000,
                "redirect_uris": uris,
                "client_name": name,
                "grant_types": ["authorization_code", "refresh_token"],
                "response_types": ["code"],
                "token_endpoint_auth_method": if secret.is_some() { "client_secret_post" } else { "none" },
                "scope": SCOPE
            });
            if let Some(secret) = secret {
                out["client_secret"] = json!(secret);
                out["client_secret_expires_at"] = json!(0);
            }
            json_response(StatusCode::CREATED, &out)
        }
        Err(e) => oauth_error(StatusCode::BAD_REQUEST, "invalid_redirect_uri", &e),
    }
}

fn authorize(inner: &Arc<Inner>, req: &Request<Incoming>) -> Response<Body> {
    let q = form::parse(req.uri().query().unwrap_or(""));
    let get = |k: &str| q.get(k).map(String::as_str);
    if get("response_type") != Some("code") {
        return html(
            StatusCode::BAD_REQUEST,
            page::closed("Unsupported sign-in request."),
        );
    }
    let request = AuthorizeRequest {
        client_id: get("client_id").unwrap_or(""),
        redirect_uri: get("redirect_uri").unwrap_or(""),
        challenge: get("code_challenge").unwrap_or(""),
        method: get("code_challenge_method").unwrap_or(""),
        state: get("state"),
        resource: get("resource"),
        scope: get("scope"),
    };
    let resource = format!("{}/mcp", base(inner, req));
    match inner.gemini.oauth.authorize(&request, &resource) {
        Ok(opened) => {
            inner.gemini.notify();
            html(StatusCode::OK, page::form(&opened.request_id, None))
        }
        Err(e) => html(StatusCode::BAD_REQUEST, page::closed(&e)),
    }
}

async fn approve(inner: &Arc<Inner>, req: Request<Incoming>) -> Response<Body> {
    let fields = form::parse(&String::from_utf8_lossy(
        &read_body(req, MAX_BODY).await.unwrap_or_default(),
    ));
    let id = fields.get("request_id").map_or("", String::as_str);
    let outcome = inner
        .gemini
        .oauth
        .approve(id, fields.get("code").map_or("", String::as_str));
    inner.gemini.notify();
    match outcome {
        Approved::Redirect(url) => {
            let mut res = empty(StatusCode::FOUND);
            if let Ok(value) = HeaderValue::from_str(&url) {
                res.headers_mut().insert(header::LOCATION, value);
            }
            res.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            res
        }
        Approved::Retry(message) => html(StatusCode::OK, page::form(id, Some(&message))),
        Approved::Closed(message) => html(StatusCode::TOO_MANY_REQUESTS, page::closed(&message)),
    }
}

async fn token(inner: &Arc<Inner>, req: Request<Incoming>) -> Response<Body> {
    let fields = form::parse(&String::from_utf8_lossy(
        &read_body(req, MAX_BODY).await.unwrap_or_default(),
    ));
    let get = |k: &str| fields.get(k).map(String::as_str);
    let client = get("client_id").unwrap_or("");
    let secret = get("client_secret");
    let oauth = &inner.gemini.oauth;
    let result = match get("grant_type") {
        Some("authorization_code") => oauth.exchange(
            client,
            secret,
            get("code").unwrap_or(""),
            get("code_verifier").unwrap_or(""),
            get("redirect_uri"),
        ),
        Some("refresh_token") => oauth.refresh(client, secret, get("refresh_token").unwrap_or("")),
        _ => Err("unsupported_grant_type"),
    };
    inner.gemini.notify();
    match result {
        Ok(t) => {
            let mut res = json_response(
                StatusCode::OK,
                &json!({
                    "access_token": t.access,
                    "token_type": "Bearer",
                    "expires_in": t.expires_in,
                    "refresh_token": t.refresh,
                    "scope": SCOPE
                }),
            );
            res.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            res
        }
        Err(e) => {
            let code = if e == "invalid_client" {
                StatusCode::UNAUTHORIZED
            } else {
                StatusCode::BAD_REQUEST
            };
            oauth_error(code, e, "the grant was refused")
        }
    }
}

async fn mcp_post(inner: &Arc<Inner>, req: Request<Incoming>) -> Response<Body> {
    let app = header_str(req.headers(), header::AUTHORIZATION)
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
        .map(str::trim)
        .and_then(|t| inner.gemini.oauth.verify(t));
    let Some(app) = app else {
        let meta = format!(
            "{}/.well-known/oauth-protected-resource/mcp",
            base(inner, &req)
        );
        let mut res = json_response(StatusCode::UNAUTHORIZED, &json!({"error": "invalid_token"}));
        if let Ok(v) = HeaderValue::from_str(&format!(
            "Bearer resource_metadata=\"{meta}\", scope=\"{SCOPE}\""
        )) {
            res.headers_mut().insert(header::WWW_AUTHENTICATE, v);
        }
        return res;
    };
    let Some(body) = read_body(req, MAX_RPC_BODY).await else {
        return empty(StatusCode::PAYLOAD_TOO_LARGE);
    };
    let Ok(message) = serde_json::from_slice::<Value>(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            &json!({"jsonrpc": "2.0", "id": null,
            "error": {"code": -32700, "message": "parse error"}}),
        );
    };
    let core = Arc::clone(&inner.core);
    let replies = match &message {
        Value::Array(batch) => {
            let mut out = Vec::new();
            for m in batch {
                out.extend(mcp::handle(&inner.gemini, core.as_ref(), app, m).await);
            }
            (!out.is_empty()).then_some(Value::Array(out))
        }
        single => mcp::handle(&inner.gemini, core.as_ref(), app, single).await,
    };
    match replies {
        Some(reply) => json_response(StatusCode::OK, &reply),
        None => empty(StatusCode::ACCEPTED),
    }
}
