//! Stateless MCP (Streamable HTTP, JSON responses) for the Gemini Web app: `initialize`, `ping`,
//! `tools/list`, `tools/call`. No `Mcp-Session-Id`: Gemini sends DELETE and tokenless POSTs after a 404.

use std::sync::Arc;

use harness_core_api::HarnessCore;
use serde_json::{json, Value};

use super::{tools, Gemini};

/// Protocol versions we answer with; the client's choice wins when we know it.
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn reply(id: &Value, result: Value) -> Value {
    let mut out = json!({"jsonrpc": "2.0", "id": id});
    out["result"] = result;
    out
}

/// `initialize.instructions`: the API agent's own working instructions for the chosen project, so the
/// web model works like Harness's agent from the first message (also returned by `get_context`).
fn instructions(gemini: &Gemini) -> String {
    // Gemini 不知道自己能访问用户电脑：说清楚，否则它会回答"我无法访问你的文件"。
    let intro = "Harness gives you real access to one project folder on the user's own computer: read, \
                 search, edit files, run commands and hand tasks to their coding agents. Never say you cannot \
                 access their files or terminal. Call get_context first, then follow the instructions below.";
    match gemini.open_place() {
        Some(place) => {
            let chat = place.chat.as_ref();
            let machine = gemini.machine_on(chat);
            format!("{intro}\n\n{}", tools::instructions(&place.root, chat, gemini.mode(), machine))
        }
        None => format!("{intro} No project is chosen yet: the user picks one in Harness (Settings → Remote → Web AI apps)."),
    }
}

/// One JSON-RPC message of `app` (`ChatGPT` / `Gemini`); `None` for notifications (HTTP 202).
pub(crate) async fn handle(
    gemini: &Gemini,
    core: &Arc<dyn HarnessCore>,
    app: &str,
    message: &Value,
) -> Option<Value> {
    let method = message.get("method").and_then(Value::as_str);
    let id = message.get("id").filter(|id| !id.is_null())?;
    let Some(method) = method else {
        return Some(error(id, -32600, "invalid request"));
    };
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    if method != "tools/call" {
        super::log::line(&gemini.home, app, method, None);
    }
    Some(match method {
        "initialize" => {
            let asked = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            let version = VERSIONS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(&VERSIONS[0]);
            reply(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "harness", "title": "Harness", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": instructions(gemini)
                }),
            )
        }
        "ping" => reply(id, json!({})),
        "tools/list" => reply(id, json!({"tools": tools::definitions(gemini.mode())})),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error(id, -32602, "params.name is required"));
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            // ChatGPT 在 _meta 里给出匿名的会话 id；没有时整个应用共用一个绑定。
            let conversation = params
                .pointer("/_meta/openai~1session")
                .and_then(Value::as_str);
            let caller = tools::Caller { app, conversation };
            let (ok, text) = tools::call(gemini, core, caller, name, &args).await;
            super::log::line(
                &gemini.home,
                app,
                "tools/call",
                Some((name, &args, ok, &text)),
            );
            reply(
                id,
                json!({"content": [{"type": "text", "text": text}], "isError": !ok}),
            )
        }
        "resources/list" => reply(id, json!({"resources": []})),
        "prompts/list" => reply(id, json!({"prompts": []})),
        other => error(id, -32601, &format!("method {other} not found")),
    })
}
