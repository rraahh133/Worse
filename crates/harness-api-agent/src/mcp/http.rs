//! MCP Streamable HTTP transport: every JSON-RPC message is a POST to the server URL; the answer is either a
//! JSON body or an SSE stream that carries it. The `Mcp-Session-Id` the server hands out in `initialize` is
//! sent back with every later request.

use std::time::Duration;

use futures_util::StreamExt;
use serde_json::Value;

const SESSION_HEADER: &str = "mcp-session-id";

pub(super) struct Http {
    client: reqwest::Client,
    url: String,
    headers: Vec<(String, String)>,
    session: tokio::sync::Mutex<Option<String>>,
}

impl Http {
    pub(super) fn new(spec: &Value) -> Result<Self, String> {
        let url = spec
            .get("url")
            .and_then(Value::as_str)
            .filter(|u| !u.is_empty())
            .ok_or("MCP server without url")?
            .to_owned();
        let headers = spec
            .get("headers")
            .and_then(Value::as_array)
            .map(|pairs| {
                pairs
                    .iter()
                    .filter_map(|p| {
                        Some((
                            p.get("name")?.as_str()?.to_owned(),
                            p.get("value")?.as_str()?.to_owned(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .build()
            .map_err(|e| format!("{url}: {e}"))?;
        Ok(Self {
            client,
            url,
            headers,
            session: tokio::sync::Mutex::new(None),
        })
    }

    fn request(&self, session: Option<&str>) -> reqwest::RequestBuilder {
        let mut request = self
            .client
            .post(&self.url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(
                reqwest::header::ACCEPT,
                "application/json, text/event-stream",
            );
        for (name, value) in &self.headers {
            request = request.header(name, value);
        }
        if let Some(session) = session {
            request = request.header(SESSION_HEADER, session);
        }
        request
    }

    /// Sends a notification (no answer expected).
    pub(super) async fn notify(&self, message: &Value) -> Result<(), String> {
        let session = self.session.lock().await.clone();
        let response = self
            .request(session.as_deref())
            .body(message.to_string())
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("MCP HTTP {}", response.status()))
        }
    }

    /// Sends request `message` and returns the JSON-RPC answer with id `id`.
    pub(super) async fn call(
        &self,
        id: u64,
        message: &Value,
        limit: Duration,
    ) -> Result<Value, String> {
        let session = self.session.lock().await.clone();
        let exchange = async {
            let response = self
                .request(session.as_deref())
                .body(message.to_string())
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !response.status().is_success() {
                return Err(format!("MCP HTTP {}", response.status()));
            }
            if let Some(new) = response
                .headers()
                .get(SESSION_HEADER)
                .and_then(|v| v.to_str().ok())
            {
                *self.session.lock().await = Some(new.to_owned());
            }
            let sse = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|t| t.starts_with("text/event-stream"));
            if sse {
                answer_in_stream(response, id).await
            } else {
                let text = response.text().await.map_err(|e| e.to_string())?;
                let parsed: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                answer_in(parsed, id).ok_or_else(|| "MCP HTTP answer without a result".to_owned())
            }
        };
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("call");
        tokio::time::timeout(limit, exchange)
            .await
            .map_err(|_| format!("MCP {method} timed out"))?
    }
}

/// The answer with id `id` in a JSON body (one message or a batch).
fn answer_in(body: Value, id: u64) -> Option<Value> {
    let matches =
        |m: &Value| m.get("id").and_then(Value::as_u64) == Some(id) && m.get("method").is_none();
    match body {
        Value::Array(items) => items.into_iter().find(matches),
        message if matches(&message) => Some(message),
        _ => None,
    }
}

/// Reads SSE events until the one answering `id`.
async fn answer_in_stream(response: reqwest::Response, id: u64) -> Result<Value, String> {
    let mut stream = response.bytes_stream();
    let mut buffer = String::new();
    let mut data = String::new();
    while let Some(chunk) = stream.next().await {
        buffer.push_str(&String::from_utf8_lossy(&chunk.map_err(|e| e.to_string())?));
        while let Some(end) = buffer.find('\n') {
            let line: String = buffer.drain(..=end).collect();
            let line = line.trim_end_matches(['\r', '\n']);
            if let Some(rest) = line.strip_prefix("data:") {
                data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
            } else if line.is_empty() && !data.is_empty() {
                let event = std::mem::take(&mut data);
                if let Some(answer) = serde_json::from_str(&event)
                    .ok()
                    .and_then(|v| answer_in(v, id))
                {
                    return Ok(answer);
                }
            }
        }
    }
    if let Some(answer) = serde_json::from_str(&data)
        .ok()
        .and_then(|v| answer_in(v, id))
    {
        return Ok(answer);
    }
    Err("MCP HTTP stream ended without an answer".to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::answer_in;
    use serde_json::json;

    #[test]
    fn answers_are_found_by_id() {
        let one = json!({"jsonrpc": "2.0", "id": 3, "result": {}});
        assert_eq!(answer_in(one.clone(), 3), Some(one));
        let batch =
            json!([{"jsonrpc": "2.0", "method": "notifications/progress"}, {"id": 4, "result": 1}]);
        assert_eq!(answer_in(batch, 4).unwrap()["result"], 1);
        assert!(answer_in(json!({"id": 3, "method": "ping"}), 3).is_none());
    }
}
