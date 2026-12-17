//! `<HARNESS_HOME>/logs/web-ai.log`: one line per MCP request of a web AI app (method, tool, its main argument,
//! result), so a web model that says it "cannot read the folder" can be checked against what it really sent.
//! Local only; rotates to `web-ai.log.old` at 1 MB.

use std::io::Write as _;

use serde_json::Value;

const MAX_BYTES: u64 = 1024 * 1024;

fn short(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        format!("{}…", flat.chars().take(max).collect::<String>())
    }
}

/// Appends one line; errors are ignored (logging never breaks a call).
pub(crate) fn line(app: &str, method: &str, tool: Option<(&str, &Value, bool, &str)>) {
    let Some(home) = harness_config::harness_home() else {
        return;
    };
    let dir = home.join("logs");
    let path = dir.join("web-ai.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join("web-ai.log.old"));
    }
    let mut text = format!("{} {app} {method}", super::oauth::now_ms());
    if let Some((name, args, ok, result)) = tool {
        let arg = ["path", "command", "pattern", "kind", "id", "session_id"]
            .iter()
            .find_map(|k| {
                args.get(*k)
                    .and_then(Value::as_str)
                    .map(|v| format!(" {k}={v:?}"))
            })
            .unwrap_or_default();
        let status = if ok { "ok" } else { "ERR" };
        let (arg, result) = (short(&arg, 200), short(result, 300));
        text = format!("{text} {name}{arg} -> {status} {result}");
    }
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{text}");
    }
}
