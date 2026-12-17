//! Gemini Web through the relay: the relay forwards Gemini's plain HTTPS requests to `https://<relay>/<id>/g/…`
//! as `{"t":"http"}` text frames; they are answered by this crate's loopback server. Only Gemini Web paths pass
//! (OAuth + `/mcp`, which carry their own tokens); phones keep their end-to-end encrypted channel.

use std::net::SocketAddr;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use bytes::Bytes;
use http::{header, HeaderValue, Method, Request};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use tokio::net::TcpStream;

use crate::http::gemini::{ours, RELAY_HEADER};

const MAX_BODY: usize = 1024 * 1024;
/// Request headers Gemini may set; everything else is dropped.
const PASS_IN: [header::HeaderName; 3] =
    [header::CONTENT_TYPE, header::AUTHORIZATION, header::ACCEPT];
/// Response headers the relay hands back to Gemini.
const PASS_OUT: [header::HeaderName; 7] = [
    header::CONTENT_TYPE,
    header::LOCATION,
    header::WWW_AUTHENTICATE,
    header::CACHE_CONTROL,
    header::ALLOW,
    header::CONTENT_SECURITY_POLICY,
    header::X_FRAME_OPTIONS,
];

/// Answers one forwarded request; the reply frame is `{"t":"http","r":<id>,"s":<status>,"h":{…},"b":<base64>}`.
pub(super) async fn answer(local: SocketAddr, key: String, message: Value) -> String {
    let rid = message.get("r").cloned().unwrap_or(Value::Null);
    let (status, headers, body) = request(local, &key, &message)
        .await
        .unwrap_or_else(|status| (status, serde_json::Map::new(), Bytes::new()));
    json!({ "t": "http", "r": rid, "s": status, "h": headers, "b": STANDARD.encode(body) })
        .to_string()
}

/// `/mcp`, `/oauth/…`, `/.well-known/oauth-…` (query allowed), nothing that escapes them.
fn allowed(path: &str) -> bool {
    let route = path.split('?').next().unwrap_or_default();
    ours(route) && !path.contains("..") && path.bytes().all(|b| b.is_ascii_graphic())
}

type Answer = (u16, serde_json::Map<String, Value>, Bytes);

async fn request(local: SocketAddr, key: &str, message: &Value) -> Result<Answer, u16> {
    let path = message
        .get("p")
        .and_then(Value::as_str)
        .filter(|p| allowed(p))
        .ok_or(404_u16)?;
    let method = match message.get("m").and_then(Value::as_str) {
        Some("GET") => Method::GET,
        Some("POST") => Method::POST,
        Some("DELETE") => Method::DELETE,
        Some("HEAD") => Method::HEAD,
        _ => return Err(405),
    };
    let body = match message.get("b").and_then(Value::as_str) {
        Some(text) if !text.is_empty() => STANDARD.decode(text).map_err(|_| 400_u16)?,
        _ => Vec::new(),
    };
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, local.to_string())
        .header(RELAY_HEADER, key);
    if let Some(headers) = message.get("h").and_then(Value::as_object) {
        for name in &PASS_IN {
            let value = headers.get(name.as_str()).and_then(Value::as_str);
            if let Some(value) = value.and_then(|v| HeaderValue::from_str(v).ok()) {
                req = req.header(name, value);
            }
        }
    }
    let req = req
        .body(Full::new(Bytes::from(body)))
        .map_err(|_| 400_u16)?;
    let tcp = TcpStream::connect(local).await.map_err(|_| 502_u16)?;
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tcp))
        .await
        .map_err(|_| 502_u16)?;
    tokio::spawn(conn);
    let res = sender.send_request(req).await.map_err(|_| 502_u16)?;
    let status = res.status().as_u16();
    let mut headers = serde_json::Map::new();
    for name in &PASS_OUT {
        if let Some(value) = res.headers().get(name).and_then(|v| v.to_str().ok()) {
            headers.insert(name.as_str().to_owned(), json!(value));
        }
    }
    let body = Limited::new(res.into_body(), MAX_BODY)
        .collect()
        .await
        .map_err(|_| 502_u16)?
        .to_bytes();
    Ok((status, headers, body))
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_gemini_paths_pass() {
        assert!(allowed("/mcp"));
        assert!(allowed("/oauth/authorize?client_id=a&state=b"));
        assert!(allowed("/.well-known/oauth-protected-resource/mcp"));
        assert!(!allowed("/api/v1/status"));
        assert!(!allowed("/oauth/../api/v1/status"));
        assert!(!allowed("/"));
    }
}
