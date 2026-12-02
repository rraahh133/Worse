//! `browser_network`: the agent's view of the network capture (`capture`).

use std::fmt::Write as _;
use std::path::Path;

use serde_json::{json, Value};

use crate::capture::{report, store};
use crate::mcp::success;

/// Tool definition for `tools::list`.
#[must_use]
pub fn definition() -> Value {
    json!({
        "name": "browser_network",
        "description": "Network capture of the Harness browser (like HTTP Toolkit): every request of every tab, popup, \
    frame and worker with headers (cookies included) and bodies. action list (default): recent requests, filter by \
    text (URL/method/type), method and status (\"4\" = 4xx); get: everything about request id, curl: it as a cURL \
    command; export: write a HAR file; clear; start / stop recording; status.",
        "inputSchema": {"type": "object", "properties": {
            "action": {"type": "string", "enum": ["list", "get", "curl", "export", "clear", "start", "stop", "status"]},
            "id": {"type": "integer", "description": "Request id (#n in list)"},
            "filter": {"type": "string"},
            "method": {"type": "string"},
            "status": {"type": "string"},
            "limit": {"type": "integer", "description": "list: newest N (default 50)"},
            "max_chars": {"type": "integer", "description": "get: body characters shown (default 20000)"},
            "path": {"type": "string", "description": "export: file to write (default under the capture folder)"}
        }, "required": []}
    })
}

fn arg<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

fn num(args: &Value, key: &str, default: u64) -> u64 {
    args.get(key).and_then(Value::as_u64).unwrap_or(default)
}

/// Runs the tool; needs no browser connection.
///
/// # Errors
/// Unknown request id or unwritable export path.
pub fn run(home: &Path, args: &Value) -> Result<Value, String> {
    let state = if store::is_on(home) { "on" } else { "off" };
    let by_id = || {
        let id = num(args, "id", 0);
        store::entry(home, id).ok_or_else(|| format!("no request #{id}"))
    };
    let text = match arg(args, "action") {
        "start" => {
            store::set_on(home, true);
            "Recording on. Requests from now on are captured.".to_owned()
        }
        "stop" => {
            store::set_on(home, false);
            "Recording off.".to_owned()
        }
        "clear" => {
            store::clear(home);
            "Capture cleared.".to_owned()
        }
        "status" => format!(
            "Recording {state}; {} requests captured in {}",
            store::entries(home).len(),
            store::dir(home).display()
        ),
        "get" => {
            let max = usize::try_from(num(args, "max_chars", 20_000)).unwrap_or(20_000);
            report::detail(home, &by_id()?, max)
        }
        "curl" => report::curl(home, &by_id()?),
        "export" => {
            let list = report::matching(
                home,
                arg(args, "filter"),
                arg(args, "method"),
                arg(args, "status"),
            );
            let path = match arg(args, "path") {
                "" => store::dir(home).join(format!("capture-{}.har", store::last_id(home))),
                p => p.into(),
            };
            let har = report::har(home, &list);
            std::fs::write(&path, har.to_string())
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            format!("Wrote {} requests to {}", list.len(), path.display())
        }
        _ => {
            let list = report::matching(
                home,
                arg(args, "filter"),
                arg(args, "method"),
                arg(args, "status"),
            );
            let limit = usize::try_from(num(args, "limit", 50)).unwrap_or(50);
            let mut out = format!(
                "Recording {state}. {} matching requests{}:\n",
                list.len(),
                if list.len() > limit {
                    format!(", newest {limit}")
                } else {
                    String::new()
                }
            );
            for e in &list[list.len().saturating_sub(limit)..] {
                let _ = writeln!(out, "{}", report::line(e));
            }
            out
        }
    };
    Ok(success(&text))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn text(v: &Value) -> String {
        v["content"][0]["text"].as_str().unwrap().to_owned()
    }

    #[test]
    fn list_get_curl_export() {
        let home = std::env::temp_dir().join(format!("hb-net-{}", std::process::id()));
        store::clear(&home);
        let entry = json!({"id": 7, "method": "POST", "url": "https://api.example.com/login", "type": "Fetch",
            "status": 401, "size": 120, "ms": 33, "reqHeaders": {"content-type": "application/json"},
            "resHeaders": {"set-cookie": "a=1"}, "mime": "application/json"});
        store::append(&home, &entry);
        store::write_body(&home, 7, "req", br#"{"user":"x"}"#);
        store::write_body(&home, 7, "res", br#"{"error":"bad"}"#);
        let list = text(&run(&home, &json!({"status": "4"})).unwrap());
        assert!(list.contains("#7 POST 401 Fetch"), "{list}");
        assert!(text(&run(&home, &json!({"filter": "nothing"})).unwrap()).contains("0 matching"));
        let get = text(&run(&home, &json!({"action": "get", "id": 7})).unwrap());
        assert!(
            get.contains(r#"{"user":"x"}"#) && get.contains("set-cookie: a=1"),
            "{get}"
        );
        let curl = text(&run(&home, &json!({"action": "curl", "id": 7})).unwrap());
        assert!(
            curl.contains("-X POST") && curl.contains("--data-raw"),
            "{curl}"
        );
        let har = home.join("x.har");
        run(
            &home,
            &json!({"action": "export", "path": har.to_string_lossy()}),
        )
        .unwrap();
        let har: Value = serde_json::from_str(&std::fs::read_to_string(&har).unwrap()).unwrap();
        assert_eq!(
            har["log"]["entries"][0]["request"]["postData"]["text"],
            r#"{"user":"x"}"#
        );
        let _ = std::fs::remove_dir_all(&home);
    }
}
