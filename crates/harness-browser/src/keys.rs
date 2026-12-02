//! Key names → `DevTools` key events.

pub const ALT: u32 = 1;
pub const CTRL: u32 = 2;
pub const META: u32 = 4;
pub const SHIFT: u32 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub value: String,
    pub code: String,
    pub vk: u32,
    /// Text the key types (none for Enter-like and navigation keys sent as raw keys).
    pub text: Option<String>,
}

fn named(name: &str) -> Option<Key> {
    let (key, code, vk, text): (&str, &str, u32, Option<&str>) =
        match name.to_ascii_lowercase().as_str() {
            "enter" | "return" => ("Enter", "Enter", 13, Some("\r")),
            "tab" => ("Tab", "Tab", 9, None),
            "escape" | "esc" => ("Escape", "Escape", 27, None),
            "backspace" => ("Backspace", "Backspace", 8, None),
            "delete" | "del" => ("Delete", "Delete", 46, None),
            "space" => (" ", "Space", 32, Some(" ")),
            "arrowup" | "up" => ("ArrowUp", "ArrowUp", 38, None),
            "arrowdown" | "down" => ("ArrowDown", "ArrowDown", 40, None),
            "arrowleft" | "left" => ("ArrowLeft", "ArrowLeft", 37, None),
            "arrowright" | "right" => ("ArrowRight", "ArrowRight", 39, None),
            "home" => ("Home", "Home", 36, None),
            "end" => ("End", "End", 35, None),
            "pageup" => ("PageUp", "PageUp", 33, None),
            "pagedown" => ("PageDown", "PageDown", 34, None),
            "f5" => ("F5", "F5", 116, None),
            _ => return None,
        };
    Some(Key {
        value: key.into(),
        code: code.into(),
        vk,
        text: text.map(str::to_owned),
    })
}

/// One typed character as a key.
#[must_use]
pub fn char_key(c: char) -> Key {
    let upper = c.to_ascii_uppercase();
    let (code, vk) = if upper.is_ascii_alphabetic() {
        (format!("Key{upper}"), u32::from(upper))
    } else if c.is_ascii_digit() {
        (format!("Digit{c}"), u32::from(c))
    } else {
        (String::new(), 0)
    };
    Key {
        value: c.to_string(),
        code,
        vk,
        text: Some(c.to_string()),
    }
}

/// `Control+Shift+t` → key `t` with Ctrl and Shift.
///
/// # Errors
/// Unknown key name.
pub fn parse(combo: &str) -> Result<(Key, u32), String> {
    let parts: Vec<&str> = combo.split('+').map(str::trim).collect();
    let (last, mods) = match parts.split_last() {
        // "Control++" means the plus key.
        Some((&"", rest)) if !rest.is_empty() => ("+", &rest[..rest.len() - 1]),
        Some((last, rest)) => (*last, rest),
        None => return Err("no key given".into()),
    };
    let mut modifiers = 0;
    for m in mods {
        modifiers |= match m.to_ascii_lowercase().as_str() {
            "control" | "ctrl" => CTRL,
            "alt" | "option" => ALT,
            "shift" => SHIFT,
            "meta" | "cmd" | "command" | "win" => META,
            other => return Err(format!("unknown modifier {other}")),
        };
    }
    if let Some(key) = named(last) {
        return Ok((key, modifiers));
    }
    let mut chars = last.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Ok((char_key(c), modifiers)),
        _ => Err(format!(
            "unknown key {last}; use a single character or Enter, Tab, Escape, Backspace, Delete, Space, \
             ArrowUp/Down/Left/Right, Home, End, PageUp, PageDown"
        )),
    }
}

/// Slint reports special keys as private-use characters; their names for `parse`.
pub fn slint_special(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{8}' => "Backspace",
        '\t' => "Tab",
        '\n' | '\r' => "Enter",
        '\u{1b}' => "Escape",
        '\u{7f}' => "Delete",
        '\u{F700}' => "ArrowUp",
        '\u{F701}' => "ArrowDown",
        '\u{F702}' => "ArrowLeft",
        '\u{F703}' => "ArrowRight",
        '\u{F729}' => "Home",
        '\u{F72B}' => "End",
        '\u{F72C}' => "PageUp",
        '\u{F72D}' => "PageDown",
        _ => return None,
    })
}

/// Sends one key from the live view (Slint text + modifier bits) to the page.
pub(crate) async fn send(page: &crate::actions::Page<'_>, text: &str, modifiers: u32) {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.clone().next()) else {
        // Several characters at once (input method): plain text.
        if !text.is_empty() {
            let _ = page.insert_text(text).await;
        }
        return;
    };
    if let Some(name) = slint_special(c) {
        if let Ok((key, _)) = parse(name) {
            let _ = page.key(&key, modifiers).await;
        }
        return;
    }
    // Modifier keys alone and other private-use keys (F1…) are not forwarded.
    if c.is_control() || ('\u{E000}'..='\u{F8FF}').contains(&c) {
        return;
    }
    let _ = page.key(&char_key(c), modifiers).await;
}

#[cfg(test)]
mod tests {
    use super::{parse, CTRL, SHIFT};

    #[test]
    fn parses_combos() {
        let (key, mods) = parse("Control+Shift+t").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((key.value.as_str(), key.vk, mods), ("t", 84, CTRL | SHIFT));
        let (key, mods) = parse("Enter").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((key.code.as_str(), mods), ("Enter", 0));
        assert!(parse("Hyper+x").is_err());
    }
}
