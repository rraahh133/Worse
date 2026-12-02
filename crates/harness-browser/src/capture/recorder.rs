//! The recorder: one connection to the shared browser that auto-attaches to every tab, popup, frame and worker,
//! turns their `Network` events into finished requests and writes them with `store`. It never starts the
//! browser; it follows it while it runs.

use std::collections::HashMap;
use std::path::Path;

use base64::Engine as _;
use serde_json::{json, Map, Value};

use super::store;
use crate::cdp::{Cdp, Events};

/// Bodies larger than this are not kept.
const MAX_BODY: usize = 8 * 1024 * 1024;

/// One request in flight.
struct Pending {
    entry: Map<String, Value>,
    /// Monotonic start (s), for the duration.
    start: f64,
    has_post: bool,
}

pub(super) struct Recorder<'a> {
    pub cdp: &'a Cdp,
    pub home: &'a Path,
    pub next: u64,
    /// `(session, requestId)` → request.
    pending: HashMap<(String, String), Pending>,
    /// Raw headers (with cookies) that came before their request / response.
    early_req: HashMap<(String, String), Value>,
    early_res: HashMap<(String, String), Value>,
    /// session → target id (the tab or frame it belongs to).
    targets: HashMap<String, String>,
    written: u64,
}

fn s<'v>(v: &'v Value, k: &str) -> &'v str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

/// Media, images and fonts are listed but their bodies are not kept.
fn keeps_body(entry: &Map<String, Value>) -> bool {
    let kind = entry.get("type").and_then(Value::as_str).unwrap_or("");
    let mime = entry.get("mime").and_then(Value::as_str).unwrap_or("");
    !matches!(kind, "Image" | "Media" | "Font")
        && !["image/", "video/", "audio/", "font/"]
            .iter()
            .any(|p| mime.starts_with(p))
}

impl<'a> Recorder<'a> {
    pub fn new(cdp: &'a Cdp, home: &'a Path) -> Self {
        Self {
            cdp,
            home,
            next: store::last_id(home) + 1,
            pending: HashMap::new(),
            early_req: HashMap::new(),
            early_res: HashMap::new(),
            targets: HashMap::new(),
            written: 0,
        }
    }

    /// Attaches to everything the browser has and will open.
    pub async fn start(&self) -> Result<(), String> {
        self.cdp
            .call("Target.setDiscoverTargets", json!({"discover": true}), None)
            .await?;
        self.auto_attach(None).await
    }

    async fn auto_attach(&self, session: Option<&str>) -> Result<(), String> {
        self.cdp
            .call(
                "Target.setAutoAttach",
                json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true}),
                session,
            )
            .await
            .map(|_| ())
    }

    /// Runs until the browser goes away or recording is turned off.
    pub async fn run(&mut self, events: &mut Events) {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
        loop {
            tokio::select! {
                event = events.recv() => {
                    let Some(event) = event else { return };
                    self.event(&event).await;
                }
                _ = tick.tick() => {
                    if self.cdp.closed() || !store::is_on(self.home) {
                        return;
                    }
                    // 永不结束的请求（长连接）和没配上对的原始头不能无限累积。
                    for map_len in [self.pending.len(), self.early_req.len() + self.early_res.len()] {
                        if map_len > 5000 {
                            self.pending.clear();
                            self.early_req.clear();
                            self.early_res.clear();
                        }
                    }
                }
            }
        }
    }

    async fn event(&mut self, event: &Value) {
        let p = event.get("params").cloned().unwrap_or(Value::Null);
        let session = s(event, "sessionId").to_owned();
        let key = (session.clone(), s(&p, "requestId").to_owned());
        match s(event, "method") {
            "Target.attachedToTarget" => self.attached(&p).await,
            "Target.detachedFromTarget" => {
                self.targets.remove(s(&p, "sessionId"));
            }
            "Network.requestWillBeSent" => self.request(key, &p),
            "Network.requestWillBeSentExtraInfo" => {
                let headers = p.get("headers").cloned().unwrap_or(Value::Null);
                match self.pending.get_mut(&key) {
                    Some(req) => {
                        req.entry.insert("reqHeaders".into(), headers);
                    }
                    None => {
                        self.early_req.insert(key, headers);
                    }
                }
            }
            "Network.responseReceived" => {
                let res = p.get("response").cloned().unwrap_or(Value::Null);
                if let Some(req) = self.pending.get_mut(&key) {
                    fill_response(&mut req.entry, &res);
                    if let Some(raw) = self.early_res.remove(&key) {
                        req.entry.insert("resHeaders".into(), raw);
                    }
                }
            }
            "Network.responseReceivedExtraInfo" => {
                let headers = p.get("headers").cloned().unwrap_or(Value::Null);
                match self.pending.get_mut(&key) {
                    Some(req) if req.entry.contains_key("status") => {
                        req.entry.insert("resHeaders".into(), headers);
                    }
                    _ => {
                        self.early_res.insert(key, headers);
                    }
                }
            }
            "Network.loadingFinished" => {
                if let Some(req) = self.pending.remove(&key) {
                    let size = f(&p, "encodedDataLength");
                    self.finish(&key.0, &key.1, req, f(&p, "timestamp"), size, None)
                        .await;
                }
            }
            "Network.loadingFailed" => {
                if let Some(req) = self.pending.remove(&key) {
                    let error = s(&p, "errorText").to_owned();
                    self.finish(&key.0, &key.1, req, f(&p, "timestamp"), 0.0, Some(error))
                        .await;
                }
            }
            _ => {}
        }
    }

    /// A new tab, popup, frame or worker: record it, then let it run.
    async fn attached(&mut self, p: &Value) {
        let session = s(p, "sessionId").to_owned();
        let info = p.get("targetInfo").cloned().unwrap_or(Value::Null);
        self.targets
            .insert(session.clone(), s(&info, "targetId").to_owned());
        let buffers =
            json!({"maxTotalBufferSize": 100_000_000, "maxResourceBufferSize": 10_000_000});
        let _ = self
            .cdp
            .call("Network.enable", buffers, Some(&session))
            .await;
        let _ = self.auto_attach(Some(&session)).await;
        // 修复：等待调试器的新目标必须放行，否则新标签页会一直卡住。
        let _ = self
            .cdp
            .call("Runtime.runIfWaitingForDebugger", json!({}), Some(&session))
            .await;
    }

    fn request(&mut self, key: (String, String), p: &Value) {
        let req = p.get("request").cloned().unwrap_or(Value::Null);
        // A redirect reuses the request id: the earlier hop ends here with the redirect response.
        if let Some(redirect) = p.get("redirectResponse") {
            if let Some(mut hop) = self.pending.remove(&key) {
                fill_response(&mut hop.entry, redirect);
                self.write(hop, f(p, "timestamp"), 0.0, None, None);
            }
        }
        let mut entry = Map::new();
        entry.insert("time".into(), json!((f(p, "wallTime") * 1000.0).round()));
        entry.insert(
            "tab".into(),
            json!(self.targets.get(&key.0).cloned().unwrap_or_default()),
        );
        entry.insert("type".into(), json!(s(p, "type")));
        entry.insert("method".into(), json!(s(&req, "method")));
        entry.insert("url".into(), json!(s(&req, "url")));
        let headers = self
            .early_req
            .remove(&key)
            .or_else(|| req.get("headers").cloned())
            .unwrap_or(Value::Null);
        entry.insert("reqHeaders".into(), headers);
        let has_post = req.get("hasPostData").and_then(Value::as_bool) == Some(true);
        if let Some(body) = req.get("postData").and_then(Value::as_str) {
            entry.insert("postData".into(), json!(body));
        }
        let start = f(p, "timestamp");
        self.pending.insert(
            key,
            Pending {
                entry,
                start,
                has_post,
            },
        );
    }

    async fn finish(
        &mut self,
        session: &str,
        request_id: &str,
        mut req: Pending,
        end: f64,
        size: f64,
        error: Option<String>,
    ) {
        if req.has_post && !req.entry.contains_key("postData") {
            if let Ok(r) = self
                .cdp
                .call(
                    "Network.getRequestPostData",
                    json!({"requestId": request_id}),
                    Some(session),
                )
                .await
            {
                req.entry
                    .insert("postData".into(), json!(s(&r, "postData")));
            }
        }
        let mut body = None;
        if error.is_none() && keeps_body(&req.entry) {
            if let Ok(r) = self
                .cdp
                .call(
                    "Network.getResponseBody",
                    json!({"requestId": request_id}),
                    Some(session),
                )
                .await
            {
                let text = s(&r, "body");
                body = if r.get("base64Encoded").and_then(Value::as_bool) == Some(true) {
                    base64::engine::general_purpose::STANDARD.decode(text).ok()
                } else {
                    Some(text.as_bytes().to_vec())
                };
            }
        }
        self.write(req, end, size, error, body);
    }

    fn write(
        &mut self,
        req: Pending,
        end: f64,
        size: f64,
        error: Option<String>,
        body: Option<Vec<u8>>,
    ) {
        let id = self.next;
        self.next += 1;
        let mut entry = req.entry;
        entry.insert("id".into(), json!(id));
        entry.insert(
            "ms".into(),
            json!(((end - req.start).max(0.0) * 1000.0).round()),
        );
        entry.insert("size".into(), json!(size.round()));
        if let Some(error) = error {
            entry.insert("error".into(), json!(error));
        }
        if let Some(post) = entry.remove("postData") {
            let text = post.as_str().unwrap_or("");
            entry.insert("reqBody".into(), json!(text.len()));
            store::write_body(self.home, id, "req", text.as_bytes());
        }
        if let Some(body) = body.filter(|b| b.len() <= MAX_BODY) {
            entry.insert("resBody".into(), json!(body.len()));
            store::write_body(self.home, id, "res", &body);
        }
        store::append(self.home, &Value::Object(entry));
        self.written += 1;
        if self.written % 500 == 0 {
            store::trim(self.home);
        }
    }
}

fn fill_response(entry: &mut Map<String, Value>, res: &Value) {
    entry.insert(
        "status".into(),
        json!(res.get("status").and_then(Value::as_i64).unwrap_or(0)),
    );
    entry.insert("statusText".into(), json!(s(res, "statusText")));
    entry.insert("mime".into(), json!(s(res, "mimeType")));
    entry.insert("protocol".into(), json!(s(res, "protocol")));
    let ip = s(res, "remoteIPAddress");
    if !ip.is_empty() {
        entry.insert(
            "remote".into(),
            json!(format!("{ip}:{}", f(res, "remotePort"))),
        );
    }
    entry.insert(
        "resHeaders".into(),
        res.get("headers").cloned().unwrap_or(Value::Null),
    );
}
