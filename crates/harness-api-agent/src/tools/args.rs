//! The arguments of a tool call as a model writes them: JSON that is not quite JSON, and names it brings along from
//! other agents (`file_path`, `cmd`, `timeout`, ...).

use std::borrow::Cow;
use std::fmt::Write as _;

use serde_json::{json, Map, Value};

const PATH: &[(&str, &str)] = &[
    ("file_path", "path"),
    ("filePath", "path"),
    ("filename", "path"),
    ("file", "path"),
    ("absolute_path", "path"),
];
const READ: &[(&str, &str)] = &[
    ("start_line", "offset"),
    ("line", "offset"),
    ("lines", "limit"),
    ("max_lines", "limit"),
];
const WRITE: &[(&str, &str)] = &[("contents", "content"), ("text", "content")];
const EDIT: &[(&str, &str)] = &[
    ("old_str", "old_string"),
    ("oldText", "old_string"),
    ("old_text", "old_string"),
    ("oldString", "old_string"),
    ("new_str", "new_string"),
    ("newText", "new_string"),
    ("new_text", "new_string"),
    ("newString", "new_string"),
    ("replaceAll", "replace_all"),
];
const COMMAND: &[(&str, &str)] = &[
    ("cmd", "command"),
    ("script", "command"),
    ("timeout", TIMEOUT),
    ("timeout_seconds", TIMEOUT),
    ("timeoutSeconds", TIMEOUT),
    ("timeout_sec", TIMEOUT),
];
const TIMEOUT: &str = "timeout_secs";
/// Arguments that are whole numbers; models also send them as text.
const NUMBERS: [&str; 3] = [TIMEOUT, "offset", "limit"];
/// A plain `timeout` this large is meant in milliseconds.
const MILLISECONDS_FROM: u64 = 10_000;

// 修复：模型在 JSON 字符串里直接写换行或制表符时，整个修改被拒绝，只能把同样的内容再发一遍。
/// The arguments of a call; none at all are an empty object.
pub fn parse(arguments: &str) -> Result<Value, serde_json::Error> {
    serde_json::from_str(readable(arguments).as_deref().unwrap_or(arguments))
}

// 修复：不合法的参数原样留在历史里，会解析历史的服务商从此拒绝每一个请求，整个会话就此中断。
/// The arguments of a call as they go back to the provider with the history: always JSON.
pub fn sendable(arguments: &str) -> Cow<'_, str> {
    readable(arguments)
        .unwrap_or_else(|| Cow::Owned(json!({"invalid_json": arguments}).to_string()))
}

/// `arguments` as JSON text, unchanged where they are JSON already.
fn readable(arguments: &str) -> Option<Cow<'_, str>> {
    let json = |text: &str| serde_json::from_str::<Value>(text).is_ok();
    if arguments.trim().is_empty() {
        return Some(Cow::Borrowed("{}"));
    }
    if json(arguments) {
        return Some(Cow::Borrowed(arguments));
    }
    escaped(arguments).filter(|text| json(text)).map(Cow::Owned)
}

/// `text` with the control characters inside its strings escaped: there they can only mean themselves. `None` where
/// one follows a backslash, which has more than one reading.
fn escaped(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len() + 64);
    let (mut inside, mut after_backslash) = (false, false);
    for c in text.chars() {
        if inside && c < ' ' {
            if after_backslash {
                return None;
            }
            let _ = write!(out, "\\u{:04x}", u32::from(c));
            continue;
        }
        out.push(c);
        if after_backslash {
            after_backslash = false;
        } else if c == '"' {
            inside = !inside;
        } else {
            after_backslash = inside && c == '\\';
        }
    }
    Some(out)
}

// 修复：模型写 `timeout: "590"` 时参数被悄悄忽略，命令仍按默认 120 秒结束；`file_path` 则报缺少参数。
/// `args` with the names the built-in tool `name` knows. A known name that is already there wins.
pub fn normalize(name: &str, mut args: Value) -> Value {
    let tables: &[&[(&str, &str)]] = match name {
        "read_file" => &[PATH, READ],
        "write_file" => &[PATH, WRITE],
        "edit_file" => &[PATH, EDIT],
        "run_command" => &[COMMAND],
        _ => return args,
    };
    if let Some(map) = args.as_object_mut() {
        if let Some(ms) = map.get("timeout").and_then(whole) {
            if ms >= MILLISECONDS_FROM {
                map.insert("timeout".into(), json!(ms / 1000));
            }
        }
        for (from, to) in tables.iter().copied().flatten() {
            rename(map, from, to);
        }
        for edit in map
            .get_mut("edits")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(edit) = edit.as_object_mut() {
                for (from, to) in EDIT {
                    rename(edit, from, to);
                }
            }
        }
        for key in NUMBERS {
            if let Some(number) = map.get(key).and_then(whole) {
                map.insert(key.into(), json!(number));
            }
        }
    }
    args
}

fn rename(map: &mut Map<String, Value>, from: &str, to: &str) {
    if map.contains_key(to) {
        return;
    }
    if let Some(value) = map.remove(from) {
        map.insert(to.into(), value);
    }
}

fn whole(value: &Value) -> Option<u64> {
    match value {
        Value::String(text) => text.trim().parse().ok(),
        other => other.as_u64(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{normalize, parse, sendable};
    use serde_json::{json, Value};

    #[test]
    fn line_ends_and_tabs_written_as_they_are_mean_themselves() {
        let sent =
            "{\n\t\"path\": \"a.go\",\r\n\t\"content\": \"if x {\n\treturn \\\"é\\n\\\"\r\n}\"\n}";
        let meant = json!({"path": "a.go", "content": "if x {\n\treturn \"é\n\"\r\n}"});
        assert_eq!(parse(sent).unwrap(), meant);
        assert_eq!(
            serde_json::from_str::<Value>(&sendable(sent)).unwrap(),
            meant
        );
    }

    #[test]
    fn json_is_left_as_it_is_and_what_cannot_be_read_is_still_sent_as_json() {
        let sent = "{ \"command\" : \"ls\\n\" }";
        assert_eq!(sendable(sent), sent);
        assert_eq!(parse(" ").unwrap(), json!({}));
        assert_eq!(sendable(""), "{}");
        // Cut off, an unknown escape, and a line end after a backslash: not guessed.
        for sent in ["{\"path\": \"a", "{\"a\": \"\\d\"}", "{\"a\": \"x \\\ny\"}"] {
            assert!(parse(sent).is_err(), "{sent}");
            let kept = serde_json::from_str::<Value>(&sendable(sent)).unwrap();
            assert_eq!(kept, json!({"invalid_json": sent}));
        }
    }

    #[test]
    fn names_from_other_agents_are_understood() {
        let args = normalize("run_command", json!({"cmd": "make", "timeout": "590"}));
        assert_eq!(args, json!({"command": "make", "timeout_secs": 590}));
        let args = normalize(
            "run_command",
            json!({"command": "make", "timeout": 120_000}),
        );
        assert_eq!(args["timeout_secs"], 120);
        let args = normalize("read_file", json!({"file_path": "a.rs", "offset": "5"}));
        assert_eq!(args, json!({"path": "a.rs", "offset": 5}));
        let args = normalize(
            "edit_file",
            json!({"path": "a", "old_str": "x", "new_str": "y"}),
        );
        assert_eq!(args["old_string"], "x");
        assert_eq!(args["new_string"], "y");
    }

    #[test]
    fn a_known_name_wins_and_other_tools_are_left_alone() {
        let args = normalize(
            "write_file",
            json!({"path": "a", "file": "b", "content": "c"}),
        );
        assert_eq!(args["path"], "a");
        let args = normalize("web_fetch", json!({"file": "b"}));
        assert_eq!(args, json!({"file": "b"}));
    }
}
