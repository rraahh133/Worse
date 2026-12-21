//! Typing like a keyboard. `keys` (the default) presses real keys for letters, digits, space, Enter and Tab
//! (Shift for capitals), so apps that ignore Unicode input still get the text: games, remote desktop and VM
//! windows, some terminals. Other characters go in as Unicode. `unicode` sends everything as Unicode, the old
//! behaviour. At the `watch` speed every character waits 30–80 ms, like a person typing.

use super::pace::{jitter, Speed};
use super::{Direction, Enigo, Key, Keyboard};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Keys,
    Unicode,
}

impl Mode {
    pub(super) fn parse(value: Option<&str>) -> Result<Self, String> {
        match value.unwrap_or("keys") {
            "keys" | "auto" => Ok(Self::Keys),
            "unicode" => Ok(Self::Unicode),
            other => Err(format!("unknown typing mode {other}")),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Stroke {
    Key { key: Key, shift: bool },
    Text(char),
}

fn stroke(c: char, mode: Mode) -> Option<Stroke> {
    if c == '\r' {
        return None;
    }
    if mode == Mode::Unicode {
        return Some(Stroke::Text(c));
    }
    let key = |key, shift| Some(Stroke::Key { key, shift });
    match c {
        'a'..='z' | '0'..='9' => key(Key::Unicode(c), false),
        // enigo 把 VkKeyScan 的 Shift 位也当成键码（大写字母会打错），所以大写自己按 Shift。
        'A'..='Z' => key(Key::Unicode(c.to_ascii_lowercase()), true),
        ' ' => key(Key::Space, false),
        '\n' => key(Key::Return, false),
        '\t' => key(Key::Tab, false),
        _ => Some(Stroke::Text(c)),
    }
}

fn press(input: &mut Enigo, key: Key, shift: bool) -> Result<(), String> {
    if shift {
        input
            .key(Key::Shift, Direction::Press)
            .map_err(|e| e.to_string())?;
    }
    let result = input.key(key, Direction::Click).map_err(|e| e.to_string());
    if shift {
        let _ = input.key(Key::Shift, Direction::Release);
    }
    result
}

fn flush(input: &mut Enigo, pending: &mut String) -> Result<(), String> {
    if pending.is_empty() {
        return Ok(());
    }
    let result = input.text(pending).map_err(|e| e.to_string());
    pending.clear();
    result
}

pub(super) fn type_text(input: &mut Enigo, text: &str, mode: Mode) -> Result<(), String> {
    let gap = Speed::current().keystroke_ms();
    if mode == Mode::Unicode && gap.is_none() {
        return input.text(text).map_err(|e| e.to_string());
    }
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0x2545_F491, |d| d.as_nanos() as u64)
        | 1;
    let mut pending = String::new();
    for c in text.chars() {
        match stroke(c, mode) {
            None => continue,
            Some(Stroke::Text(c)) if gap.is_none() => {
                pending.push(c);
                continue;
            }
            Some(Stroke::Text(c)) => input.text(&c.to_string()).map_err(|e| e.to_string())?,
            Some(Stroke::Key { key, shift }) => {
                flush(input, &mut pending)?;
                press(input, key, shift)?;
            }
        }
        if let Some((lo, hi)) = gap {
            std::thread::sleep(jitter(lo, hi, &mut seed));
        }
    }
    flush(input, &mut pending)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn letters_are_keys_and_the_rest_is_unicode() {
        let k = Mode::Keys;
        assert_eq!(
            stroke('a', k),
            Some(Stroke::Key {
                key: Key::Unicode('a'),
                shift: false
            })
        );
        assert_eq!(
            stroke('Q', k),
            Some(Stroke::Key {
                key: Key::Unicode('q'),
                shift: true
            })
        );
        assert_eq!(
            stroke('\n', k),
            Some(Stroke::Key {
                key: Key::Return,
                shift: false
            })
        );
        assert_eq!(stroke('é', k), Some(Stroke::Text('é')));
        assert_eq!(stroke('!', k), Some(Stroke::Text('!')));
        assert_eq!(stroke('\r', k), None);
        assert_eq!(stroke('a', Mode::Unicode), Some(Stroke::Text('a')));
        assert_eq!(Mode::parse(None).unwrap(), Mode::Keys);
        assert!(Mode::parse(Some("morse")).is_err());
    }
}
