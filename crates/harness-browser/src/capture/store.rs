//! On-disk capture: `<home>/browser/capture/log.jsonl` holds one JSON line per finished request (metadata and
//! headers); bodies live next to it in `bodies/<id>-req` and `bodies/<id>-res`. One recorder writes, everyone
//! else only reads.

use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::launch::browser_dir;

/// The log is cut back to its newer half above this size.
const MAX_LOG: u64 = 32 * 1024 * 1024;

#[must_use]
pub fn dir(home: &Path) -> PathBuf {
    browser_dir(home).join("capture")
}

fn log(home: &Path) -> PathBuf {
    dir(home).join("log.jsonl")
}

fn bodies(home: &Path) -> PathBuf {
    dir(home).join("bodies")
}

/// File of a request (`req`) or response (`res`) body.
#[must_use]
pub fn body_path(home: &Path, id: u64, part: &str) -> PathBuf {
    bodies(home).join(format!("{id}-{part}"))
}

/// Recording is on unless the user (or an agent) turned it off.
#[must_use]
pub fn is_on(home: &Path) -> bool {
    !dir(home).join("off").exists()
}

pub fn set_on(home: &Path, on: bool) {
    let flag = dir(home).join("off");
    if on {
        let _ = std::fs::remove_file(flag);
    } else {
        let _ = std::fs::create_dir_all(dir(home));
        let _ = std::fs::write(flag, "");
    }
}

/// Appends one finished request.
pub fn append(home: &Path, entry: &Value) {
    let _ = std::fs::create_dir_all(dir(home));
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log(home))
    else {
        return;
    };
    let mut line = entry.to_string();
    line.push('\n');
    let _ = file.write_all(line.as_bytes());
}

pub fn write_body(home: &Path, id: u64, part: &str, data: &[u8]) {
    let _ = std::fs::create_dir_all(bodies(home));
    let _ = std::fs::write(body_path(home, id, part), data);
}

#[must_use]
pub fn read_body(home: &Path, id: u64, part: &str) -> Option<Vec<u8>> {
    std::fs::read(body_path(home, id, part)).ok()
}

/// Every recorded request, oldest first.
#[must_use]
pub fn entries(home: &Path) -> Vec<Value> {
    std::fs::read_to_string(log(home))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// One request by id.
#[must_use]
pub fn entry(home: &Path, id: u64) -> Option<Value> {
    entries(home).into_iter().find(|e| id_of(e) == id)
}

#[must_use]
pub fn id_of(entry: &Value) -> u64 {
    entry.get("id").and_then(Value::as_u64).unwrap_or(0)
}

/// Forgets everything recorded.
pub fn clear(home: &Path) {
    let _ = std::fs::remove_file(log(home));
    let _ = std::fs::remove_dir_all(bodies(home));
}

/// The highest id written so far (read from the end of the log).
#[must_use]
pub fn last_id(home: &Path) -> u64 {
    let Ok(mut file) = std::fs::File::open(log(home)) else {
        return 0;
    };
    let len = file.metadata().map_or(0, |m| m.len());
    let _ = file.seek(SeekFrom::Start(len.saturating_sub(256 * 1024)));
    let mut tail = String::new();
    let _ = file.read_to_string(&mut tail);
    tail.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .map(|e| id_of(&e))
        .max()
        .unwrap_or(0)
}

/// Keeps the log under [`MAX_LOG`]: drops the older half and its bodies.
pub fn trim(home: &Path) {
    if std::fs::metadata(log(home)).map_or(0, |m| m.len()) <= MAX_LOG {
        return;
    }
    let mut older = entries(home);
    let newer = older.split_off(older.len() / 2);
    let mut text = String::new();
    for e in &newer {
        text.push_str(&e.to_string());
        text.push('\n');
    }
    let _ = std::fs::write(log(home), text);
    for e in &older {
        let id = id_of(e);
        let _ = std::fs::remove_file(body_path(home, id, "req"));
        let _ = std::fs::remove_file(body_path(home, id, "res"));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn append_read_clear() {
        let home = std::env::temp_dir().join(format!("hb-capture-{}", std::process::id()));
        clear(&home);
        assert_eq!(last_id(&home), 0);
        append(&home, &json!({"id": 1, "url": "https://a"}));
        append(&home, &json!({"id": 2, "url": "https://b"}));
        write_body(&home, 2, "res", b"hello");
        assert_eq!(last_id(&home), 2);
        assert_eq!(entry(&home, 2).unwrap()["url"], "https://b");
        assert_eq!(read_body(&home, 2, "res").unwrap(), b"hello");
        set_on(&home, false);
        assert!(!is_on(&home));
        set_on(&home, true);
        assert!(is_on(&home));
        clear(&home);
        assert_eq!(entries(&home).len(), 0);
        let _ = std::fs::remove_dir_all(&home);
    }
}
