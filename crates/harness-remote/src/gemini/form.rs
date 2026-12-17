//! `application/x-www-form-urlencoded` / query strings without another dependency.

use std::collections::HashMap;
use std::fmt::Write as _;

/// Percent-encodes everything but the RFC 3986 unreserved characters.
pub(crate) fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push(h * 16 + l);
                    i += 2;
                }
                _ => out.push(b'%'),
            },
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parses `a=1&b=2` (first value wins for a repeated key).
pub(crate) fn parse(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for pair in text.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        out.entry(decode(key)).or_insert_with(|| decode(value));
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip() {
        let map = super::parse("a=x%20y&b=1+2&c=%zz&d");
        assert_eq!(map["a"], "x y");
        assert_eq!(map["b"], "1 2");
        assert_eq!(map["c"], "%zz");
        assert_eq!(map["d"], "");
        assert_eq!(super::encode("a b&c"), "a%20b%26c");
        assert_eq!(
            super::parse(&format!("s={}", super::encode("é&=")))["s"],
            "é&="
        );
    }
}
