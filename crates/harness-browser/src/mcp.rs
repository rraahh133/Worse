//! The harness-browser MCP server (`harness-slint --browser-mcp`): newline-delimited JSON-RPC on stdio.

use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::cdp::CLOSED;
use crate::page::{active_id, Browser};
use crate::tools;

pub(crate) struct Server {
    pub home: PathBuf,
    browser: Option<Browser>,
    /// `(tab id, session id)` the page tools run on.
    attached: Option<(String, String)>,
}

/// Runs the server until stdin closes.
// 修复：新版 clippy 要求返回 ExitCode 的函数上的 #[must_use] 带说明文字（CI 报 double_must_use）。
#[must_use = "the process should end with this exit code"]
pub fn run() -> ExitCode {
    let Some(home) = std::env::var_os("HARNESS_HOME").filter(|v| !v.is_empty()) else {
        eprintln!("harness browser-mcp: HARNESS_HOME is not set");
        return ExitCode::FAILURE;
    };
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return ExitCode::FAILURE;
    };
    runtime.block_on(serve(PathBuf::from(home)));
    ExitCode::SUCCESS
}

async fn serve(home: PathBuf) {
    // 网络抓包：应用没开时也由 MCP 进程录制（锁保证只有一个录制者）。
    let recording = home.clone();
    tokio::spawn(async move { crate::capture::record(&recording).await });
    let mut server = Server {
        home,
        browser: None,
        attached: None,
    };
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut out = tokio::io::stdout();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = message.get("id").cloned() else {
            continue; // notifications
        };
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let reply = match method {
            "initialize" => json!({"jsonrpc": "2.0", "id": id, "result": {
                "protocolVersion": params.get("protocolVersion").cloned().unwrap_or(json!("2024-11-05")),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "harness-browser", "version": env!("CARGO_PKG_VERSION")},
                "instructions": tools::INSTRUCTIONS
            }}),
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            "tools/list" => {
                json!({"jsonrpc": "2.0", "id": id, "result": {"tools": tools::list()}})
            }
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                let result = server.call(name, &args).await;
                json!({"jsonrpc": "2.0", "id": id, "result": result})
            }
            _ => json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": format!("unknown method {method}")}}),
        };
        let mut text = reply.to_string();
        text.push('\n');
        if out.write_all(text.as_bytes()).await.is_err() || out.flush().await.is_err() {
            break;
        }
    }
}

/// MCP tool error result.
pub(crate) fn failure(text: &str) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": true})
}

pub(crate) fn success(text: &str) -> Value {
    json!({"content": [{"type": "text", "text": text}]})
}

impl Server {
    async fn call(&mut self, name: &str, args: &Value) -> Value {
        // A browser that was closed (or crashed) since the last call is started again, once.
        for attempt in 0..2 {
            match self.run(name, args).await {
                Err(error) if error == CLOSED && attempt == 0 => {
                    self.browser = None;
                    self.attached = None;
                }
                Err(error) => return failure(&error),
                Ok(result) => return result,
            }
        }
        failure(CLOSED)
    }

    /// The connected browser (started when needed).
    pub(crate) async fn browser(&mut self) -> Result<&Browser, String> {
        let usable = matches!(&self.browser, Some(b) if !b.cdp.closed());
        if !usable {
            self.attached = None;
            let (browser, mut events) = Browser::open(&self.home).await?;
            // Page events are not used here: drain them so they do not pile up.
            tokio::spawn(async move { while events.recv().await.is_some() {} });
            self.browser = Some(browser);
        }
        self.browser.as_ref().ok_or_else(|| CLOSED.to_owned())
    }

    /// Session on the active tab, attaching when the active tab changed.
    pub(crate) async fn session(&mut self) -> Result<String, String> {
        let chosen = active_id(&self.home);
        if let Some((tab, session)) = &self.attached {
            if Some(tab) == chosen.as_ref() {
                return Ok(session.clone());
            }
        }
        let old = self.attached.take();
        let browser = self.browser().await?;
        if let Some((_, session)) = old {
            browser.detach(&session).await;
        }
        let tab = browser.active().await?;
        let session = browser.attach(&tab.id).await?;
        self.attached = Some((tab.id, session.clone()));
        Ok(session)
    }

    /// Forgets the attached page (its tab was closed or replaced).
    pub(crate) fn reset_page(&mut self) {
        self.attached = None;
    }

    pub(crate) fn cdp(&self) -> Result<&crate::cdp::Cdp, String> {
        self.browser
            .as_ref()
            .map(|b| &b.cdp)
            .ok_or_else(|| CLOSED.to_owned())
    }
}
