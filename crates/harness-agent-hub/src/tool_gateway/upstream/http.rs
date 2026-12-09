//! Streamable HTTP MCP client (spec 2025-06-18) for remote overlay servers behind the gateway. Each JSON-RPC
//! message is one POST; the reply is a JSON body or an SSE stream that carries it. The session id the server
//! assigns on `initialize` is sent back on every later request. Headers from `mcp.json` (keys) go only into
//! the request and are never logged.

use std::time::Duration;

use harness_agent_config::McpServer;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE};
use serde_json::Value;

const SESSION: &str = "mcp-session-id";

pub(super) struct HttpLink {
    rt: tokio::runtime::Runtime,
    client: reqwest::Client,
    url: String,
    headers: HeaderMap,
    session: Option<String>,
}

impl HttpLink {
    pub(super) fn new(server: &McpServer) -> Result<Self, String> {
        let url = server
            .url
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .ok_or("no url configured")?
            .to_owned();
        let _ = rustls::crypto::ring::default_provider().install_default();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("cannot start runtime: {e}"))?;
        let client = reqwest::Client::builder()
            .build()
            .map_err(|e| format!("cannot create HTTP client: {e}"))?;
        let mut headers = HeaderMap::new();
        for (name, value) in &server.headers {
            if let (Ok(name), Ok(value)) = (
                HeaderName::from_bytes(name.as_bytes()),
                HeaderValue::from_str(value),
            ) {
                headers.insert(name, value);
            }
        }
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/json, text/event-stream"),
        );
        Ok(Self {
            rt,
            client,
            url,
            headers,
            session: None,
        })
    }

    /// Sends a request and waits for the response with `id`.
    pub(super) fn request(
        &mut self,
        id: u64,
        message: &Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        let reply = self.post(message, Some(id), timeout)?;
        reply
            .ok_or_else(|| "server sent no response".to_owned())
            .and_then(|m| super::outcome(&m))
    }

    /// Sends a notification (the server answers 202 without a body).
    pub(super) fn notify(&mut self, message: &Value, timeout: Duration) -> Result<(), String> {
        self.post(message, None, timeout).map(|_| ())
    }

    fn post(
        &mut self,
        message: &Value,
        id: Option<u64>,
        timeout: Duration,
    ) -> Result<Option<Value>, String> {
        let mut headers = self.headers.clone();
        if let Some(session) = self
            .session
            .as_deref()
            .and_then(|s| HeaderValue::from_str(s).ok())
        {
            headers.insert(HeaderName::from_static(SESSION), session);
            headers.insert(
                HeaderName::from_static("mcp-protocol-version"),
                HeaderValue::from_static(super::PROTOCOL),
            );
        }
        let request = self
            .client
            .post(&self.url)
            .headers(headers)
            .timeout(timeout)
            .body(message.to_string());
        let (session, reply) = self.rt.block_on(exchange(request, id))?;
        if session.is_some() {
            self.session = session;
        }
        Ok(reply)
    }
}

fn describe(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "timed out".to_owned()
    } else if error.is_connect() {
        "cannot connect (is the server running?)".to_owned()
    } else {
        // 不带 URL：地址里可能含有令牌。
        error.without_url().to_string()
    }
}

/// One POST; returns the session id the server set (if any) and the response matching `id`.
async fn exchange(
    request: reqwest::RequestBuilder,
    id: Option<u64>,
) -> Result<(Option<String>, Option<Value>), String> {
    let mut response = request.send().await.map_err(describe)?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    let session = response
        .headers()
        .get(SESSION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let Some(id) = id else {
        return Ok((session, None));
    };
    let stream = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    if !stream {
        let body = response.bytes().await.map_err(describe)?;
        let value: Value =
            serde_json::from_slice(&body).map_err(|e| format!("invalid response: {e}"))?;
        return Ok((session, find(value, id)));
    }
    let mut events = SseLines::default();
    while let Some(chunk) = response.chunk().await.map_err(describe)? {
        for data in events.push(&chunk) {
            if let Some(found) = serde_json::from_str(&data).ok().and_then(|v| find(v, id)) {
                return Ok((session, Some(found)));
            }
        }
    }
    Ok((session, None))
}

/// The response with `id` in a message or a batch; server requests and notifications are skipped.
fn find(value: Value, id: u64) -> Option<Value> {
    match value {
        Value::Array(items) => items.into_iter().find_map(|v| find(v, id)),
        v if v.get("method").is_none() && v.get("id").and_then(Value::as_u64) == Some(id) => {
            Some(v)
        }
        _ => None,
    }
}

/// Splits an SSE byte stream into the `data` of each complete event.
#[derive(Default)]
struct SseLines {
    buf: String,
    data: Vec<String>,
}

impl SseLines {
    fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buf.push_str(&String::from_utf8_lossy(chunk));
        let mut events = Vec::new();
        while let Some(end) = self.buf.find('\n') {
            let line: String = self.buf.drain(..=end).collect();
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    events.push(self.data.join("\n"));
                    self.data.clear();
                }
            } else if let Some(rest) = line.strip_prefix("data:") {
                self.data
                    .push(rest.strip_prefix(' ').unwrap_or(rest).to_owned());
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sse_events_split_across_chunks() {
        let mut sse = SseLines::default();
        assert_eq!(
            sse.push(b"event: message\r\ndata: {\"id\":"),
            Vec::<String>::new()
        );
        let events = sse.push(b"1,\"result\":{}}\r\n\r\ndata: x\n\n");
        assert_eq!(
            events,
            vec!["{\"id\":1,\"result\":{}}".to_owned(), "x".to_owned()]
        );
    }

    #[test]
    fn find_skips_requests_and_other_ids() {
        let batch = json!([
            {"jsonrpc": "2.0", "id": 1, "method": "roots/list"},
            {"jsonrpc": "2.0", "id": 2, "result": {}},
            {"jsonrpc": "2.0", "id": 1, "result": {"ok": true}}
        ]);
        assert_eq!(
            find(batch, 1),
            Some(json!({"jsonrpc": "2.0", "id": 1, "result": {"ok": true}}))
        );
    }
}
