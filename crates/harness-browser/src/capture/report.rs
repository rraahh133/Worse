//! Reading the capture: one-line summaries, the full detail of a request, a cURL command and a HAR file.

use std::fmt::Write as _;
use std::path::Path;

use serde_json::{json, Value};

use super::store;

fn s<'v>(v: &'v Value, k: &str) -> &'v str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn n(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

/// `1.2 KB`-style size.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn size(bytes: f64) -> String {
    if bytes < 1024.0 {
        format!("{bytes:.0} B")
    } else if bytes < 1024.0 * 1024.0 {
        format!("{:.1} KB", bytes / 1024.0)
    } else {
        format!("{:.1} MB", bytes / 1024.0 / 1024.0)
    }
}

/// `200`, `ERR` or `…` (no response).
#[must_use]
pub fn status(entry: &Value) -> String {
    if entry.get("error").is_some() {
        return "ERR".into();
    }
    match n(entry, "status") {
        x if x > 0.0 => format!("{x:.0}"),
        _ => "-".into(),
    }
}

/// Requests matching `filter` (case-insensitive part of the URL, method or type), `method` and `status`
/// (`4` matches 4xx), newest last.
#[must_use]
pub fn matching(home: &Path, filter: &str, method: &str, status_prefix: &str) -> Vec<Value> {
    let filter = filter.to_lowercase();
    store::entries(home)
        .into_iter()
        .filter(|e| {
            let hay = format!("{} {} {}", s(e, "method"), s(e, "type"), s(e, "url")).to_lowercase();
            (filter.is_empty() || hay.contains(&filter))
                && (method.is_empty() || s(e, "method").eq_ignore_ascii_case(method))
                && (status_prefix.is_empty() || status(e).starts_with(status_prefix))
        })
        .collect()
}

/// One line per request.
#[must_use]
pub fn line(e: &Value) -> String {
    let url: String = s(e, "url").chars().take(180).collect();
    format!(
        "#{} {} {} {} {} {:.0} ms {}",
        store::id_of(e),
        s(e, "method"),
        status(e),
        s(e, "type"),
        size(n(e, "size")),
        n(e, "ms"),
        url
    )
}

fn headers(out: &mut String, h: Option<&Value>) {
    if let Some(Value::Object(map)) = h {
        for (k, v) in map {
            let _ = writeln!(out, "{k}: {}", v.as_str().unwrap_or(&v.to_string()));
        }
    }
}

/// Body as text for reading: UTF-8 text up to `max` characters, else a note with the file path.
#[must_use]
pub fn body_text(home: &Path, id: u64, part: &str, max: usize) -> Option<String> {
    let data = store::read_body(home, id, part)?;
    let path = store::body_path(home, id, part);
    match String::from_utf8(data) {
        Ok(text) => {
            let count = text.chars().count();
            if count <= max {
                Some(text)
            } else {
                let cut: String = text.chars().take(max).collect();
                Some(format!(
                    "{cut}\n… {count} characters in all; the whole body is in {}",
                    path.display()
                ))
            }
        }
        Err(e) => Some(format!(
            "(binary, {} bytes: {})",
            e.as_bytes().len(),
            path.display()
        )),
    }
}

/// Everything about one request.
#[must_use]
pub fn detail(home: &Path, e: &Value, max: usize) -> String {
    let id = store::id_of(e);
    let mut out = format!("#{id} {} {}\n", s(e, "method"), s(e, "url"));
    let _ = writeln!(
        out,
        "Type {} · {} {} · {} · {:.0} ms · {}{}",
        s(e, "type"),
        status(e),
        s(e, "statusText"),
        size(n(e, "size")),
        n(e, "ms"),
        s(e, "protocol"),
        match s(e, "remote") {
            "" => String::new(),
            r => format!(" · {r}"),
        }
    );
    if let Some(err) = e.get("error").and_then(Value::as_str) {
        let _ = writeln!(out, "Failed: {err}");
    }
    out.push_str("\n── Request headers\n");
    headers(&mut out, e.get("reqHeaders"));
    if let Some(body) = body_text(home, id, "req", max) {
        let _ = write!(out, "\n── Request body\n{body}\n");
    }
    out.push_str("\n── Response headers\n");
    headers(&mut out, e.get("resHeaders"));
    if let Some(body) = body_text(home, id, "res", max) {
        let _ = write!(out, "\n── Response body ({})\n{body}\n", s(e, "mime"));
    }
    out
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The request as a cURL command (pseudo-headers such as `:authority` left out).
#[must_use]
pub fn curl(home: &Path, e: &Value) -> String {
    let mut out = format!("curl {}", quote(s(e, "url")));
    if s(e, "method") != "GET" {
        let _ = write!(out, " -X {}", s(e, "method"));
    }
    if let Some(Value::Object(map)) = e.get("reqHeaders") {
        for (k, v) in map.iter().filter(|(k, _)| !k.starts_with(':')) {
            let _ = write!(
                out,
                " -H {}",
                quote(&format!("{k}: {}", v.as_str().unwrap_or("")))
            );
        }
    }
    if let Some(body) = store::read_body(home, store::id_of(e), "req") {
        let _ = write!(
            out,
            " --data-raw {}",
            quote(&String::from_utf8_lossy(&body))
        );
    }
    out
}

fn har_headers(h: Option<&Value>) -> Value {
    let list: Vec<Value> = match h {
        Some(Value::Object(map)) => map
            .iter()
            .flat_map(|(k, v)| {
                // Raw headers join repeated values with newlines (Set-Cookie).
                v.as_str()
                    .unwrap_or("")
                    .split('\n')
                    .map(|one| json!({"name": k, "value": one}))
                    .collect::<Vec<_>>()
            })
            .collect(),
        _ => Vec::new(),
    };
    Value::Array(list)
}

/// The requests as HAR 1.2.
#[must_use]
pub fn har(home: &Path, list: &[Value]) -> Value {
    let entries: Vec<Value> = list
        .iter()
        .map(|e| {
            let id = store::id_of(e);
            let text = |part| {
                store::read_body(home, id, part).map(|b| String::from_utf8_lossy(&b).into_owned())
            };
            let started = chrono_like(n(e, "time"));
            let mut request = json!({
                "method": s(e, "method"), "url": s(e, "url"), "httpVersion": s(e, "protocol"),
                "headers": har_headers(e.get("reqHeaders")), "queryString": [], "cookies": [],
                "headersSize": -1, "bodySize": e.get("reqBody").cloned().unwrap_or(json!(0))
            });
            if let Some(body) = text("req") {
                let mime = header(e.get("reqHeaders"), "content-type");
                request["postData"] = json!({"mimeType": mime, "text": body});
            }
            json!({
                "startedDateTime": started, "time": n(e, "ms"),
                "request": request,
                "response": {
                    "status": n(e, "status"), "statusText": s(e, "statusText"),
                    "httpVersion": s(e, "protocol"), "headers": har_headers(e.get("resHeaders")),
                    "cookies": [], "redirectURL": header(e.get("resHeaders"), "location"),
                    "headersSize": -1, "bodySize": n(e, "size"),
                    "content": {"size": e.get("resBody").cloned().unwrap_or(json!(0)),
                                "mimeType": s(e, "mime"), "text": text("res").unwrap_or_default()}
                },
                "cache": {}, "timings": {"send": 0, "wait": n(e, "ms"), "receive": 0},
                "serverIPAddress": s(e, "remote").rsplit_once(':').map_or("", |(ip, _)| ip)
            })
        })
        .collect();
    json!({"log": {"version": "1.2", "creator": {"name": "Harness", "version": env!("CARGO_PKG_VERSION")},
        "entries": entries}})
}

fn header(h: Option<&Value>, name: &str) -> String {
    match h {
        Some(Value::Object(map)) => map
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .and_then(|(_, v)| v.as_str())
            .unwrap_or("")
            .to_owned(),
        _ => String::new(),
    }
}

/// Unix ms → `YYYY-MM-DDTHH:MM:SS.mmmZ` (UTC; no date crate in this crate).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn chrono_like(ms: f64) -> String {
    let total = ms.max(0.0) as i64;
    let (secs, milli) = (total / 1000, total % 1000);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{milli:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_curl_quotes() {
        assert_eq!(chrono_like(0.0), "1970-01-01T00:00:00.000Z");
        assert_eq!(chrono_like(1_700_000_000_123.0), "2023-11-14T22:13:20.123Z");
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(size(2048.0), "2.0 KB");
    }
}
