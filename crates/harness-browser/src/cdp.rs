//! Minimal Chrome `DevTools` Protocol client: one WebSocket to the browser, flat sessions for pages.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

/// Longest wait for one command (navigation waits on its own, outside of this).
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

/// Events (`{"method", "params", "sessionId"}`) the browser sends unasked.
pub type Events = mpsc::UnboundedReceiver<Value>;

pub struct Cdp {
    out: mpsc::UnboundedSender<String>,
    pending: Pending,
    next: AtomicU64,
    alive: Arc<AtomicBool>,
}

impl Cdp {
    /// Connects to the browser endpoint (`ws://127.0.0.1:<port>/devtools/browser/<id>`).
    ///
    /// # Errors
    /// The browser does not answer.
    pub async fn connect(url: &str) -> Result<(Self, Events), String> {
        let (socket, _) = tokio_tungstenite::connect_async(url)
            .await
            .map_err(|e| format!("cannot reach the browser: {e}"))?;
        let (mut sink, mut stream) = socket.split();
        let (out, mut outgoing) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(text) = outgoing.recv().await {
                if sink.send(Message::text(text)).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let (events_tx, events) = mpsc::unbounded_channel();
        let waiting = Arc::clone(&pending);
        let alive = Arc::new(AtomicBool::new(true));
        let reading = Arc::clone(&alive);
        tokio::spawn(async move {
            while let Some(Ok(message)) = stream.next().await {
                let Message::Text(text) = message else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(text.as_str()) else {
                    continue;
                };
                let Some(id) = value.get("id").and_then(Value::as_u64) else {
                    let _ = events_tx.send(value);
                    continue;
                };
                let sender = waiting.lock().ok().and_then(|mut p| p.remove(&id));
                if let Some(sender) = sender {
                    let _ = sender.send(match value.get("error") {
                        Some(error) => Err(error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("browser error")
                            .to_owned()),
                        None => Ok(value.get("result").cloned().unwrap_or(Value::Null)),
                    });
                }
            }
            // Closed: the dropped senders fail every call still waiting.
            reading.store(false, Ordering::SeqCst);
            if let Ok(mut p) = waiting.lock() {
                p.clear();
            }
        });
        Ok((
            Self {
                out,
                pending,
                next: AtomicU64::new(1),
                alive,
            },
            events,
        ))
    }

    /// One command; `session` addresses a page attached with `Target.attachToTarget` (flat mode).
    ///
    /// # Errors
    /// The browser refused the command, went away, or did not answer in time.
    pub async fn call(
        &self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value, String> {
        if self.closed() {
            return Err(CLOSED.into());
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        if let Ok(mut p) = self.pending.lock() {
            p.insert(id, tx);
        }
        let mut message = json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            message["sessionId"] = json!(session);
        }
        if self.out.send(message.to_string()).is_err() {
            return Err(CLOSED.into());
        }
        match tokio::time::timeout(CALL_TIMEOUT, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(CLOSED.into()),
            Err(_) => {
                if let Ok(mut p) = self.pending.lock() {
                    p.remove(&id);
                }
                Err(format!("the browser did not answer {method} in time"))
            }
        }
    }

    /// The connection is gone (the browser closed or crashed).
    #[must_use]
    pub fn closed(&self) -> bool {
        self.out.is_closed() || !self.alive.load(Ordering::SeqCst)
    }
}

/// Error text of a call on a closed connection.
pub const CLOSED: &str = "the browser connection closed";
