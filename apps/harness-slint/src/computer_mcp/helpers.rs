use super::pace::Speed;
use super::{json, Coordinate, Duration, Enigo, Key, Mouse, Value};

fn point_schema(extra: &Value) -> Value {
    let mut properties = json!({
        "x": {"type": "number", "description": "X in pixels of the last screenshot"},
        "y": {"type": "number", "description": "Y in pixels of the last screenshot"},
        "mark": {"type": "integer", "description": "Number of a control from the last elements call, instead of x and y"}
    });
    if let (Some(base), Some(more)) = (properties.as_object_mut(), extra.as_object()) {
        for (k, v) in more {
            base.insert(k.clone(), v.clone());
        }
    }
    json!({"type": "object", "properties": properties})
}

/// Arguments every acting tool takes: whether to return the screen after it and how long to wait for it.
fn looking() -> Value {
    json!({
        "screenshot": {"type": "boolean", "description": "Return the screen after the action (default true)"},
        "wait_ms": {"type": "integer", "description": "Longest wait for the screen to settle, default 1000, max 5000"},
        "allow_harness": {"type": "boolean", "description": "Act even though Harness itself is in front (refused by default so input does not land in the Harness chat)"}
    })
}

fn schema(properties: &Value, required: &[&str]) -> Value {
    let mut all = looking();
    if let (Some(base), Some(more)) = (all.as_object_mut(), properties.as_object()) {
        for (k, v) in more {
            base.insert(k.clone(), v.clone());
        }
    }
    json!({"type": "object", "properties": all, "required": required})
}

/// Whether an action returns the screen after it (`screenshot`, default true).
pub(super) fn look(args: &Value) -> bool {
    args.get("screenshot")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

const AFTER: &str = " Returns the screen after the action once it settled (no image when nothing changed since your last image), so do not call screenshot after it.";

pub(super) fn tools() -> Value {
    let point = |extra: &Value| {
        let mut s = point_schema(extra);
        if let (Some(props), Some(more)) = (s["properties"].as_object_mut(), looking().as_object())
        {
            for (k, v) in more {
                props.insert(k.clone(), v.clone());
            }
        }
        s
    };
    json!([
        {"name": "screenshot", "description": "Capture a monitor of this computer (primary by default). Coordinates of the other tools are pixels of the last image you received. Actions already return the screen after them; call this at the start or to switch monitors.",
         "inputSchema": {"type": "object", "properties": {"monitor": {"type": "integer", "description": "Monitor index from the screenshot text"}, "format": {"type": "string", "enum": ["jpeg", "png"], "description": "png for exact pixels (small text); jpeg (default) is faster"}, "detail": {"type": "string", "enum": ["normal", "high"], "description": "high = larger image (1568 px instead of 1280) for small text"}}}},
        {"name": "click", "description": format!("Click at a point of the last image.{AFTER}"),
         "inputSchema": point(&json!({"button": {"type": "string", "enum": ["left", "right", "middle"]}, "count": {"type": "integer", "description": "1 = click, 2 = double click"}}))},
        {"name": "move", "description": "Move the mouse to a point of the last image.", "inputSchema": point_schema(&json!({}))},
        {"name": "drag", "description": format!("Drag with the left button from (x, y) to (to_x, to_y).{AFTER}"),
         "inputSchema": schema(&json!({"x": {"type": "number"}, "y": {"type": "number"}, "to_x": {"type": "number"}, "to_y": {"type": "number"}}), &["x", "y", "to_x", "to_y"])},
        {"name": "scroll", "description": format!("Scroll at a point; dy > 0 scrolls down, dx > 0 scrolls right (wheel notches).{AFTER}"),
         "inputSchema": point(&json!({"dx": {"type": "integer"}, "dy": {"type": "integer"}}))},
        {"name": "type", "description": format!("Type text into the focused control.{AFTER}"),
         "inputSchema": schema(&json!({"text": {"type": "string"}, "mode": {"type": "string", "enum": ["keys", "unicode"], "description": "keys (default) presses real keys like a keyboard; unicode inserts characters directly"}}), &["text"])},
        {"name": "key", "description": format!("Press keys, e.g. \"enter\", \"ctrl+c\", \"alt+tab\", \"ctrl+shift+t\". Several combos may be separated by spaces.{AFTER}"),
         "inputSchema": schema(&json!({"keys": {"type": "string"}}), &["keys"])},
        {"name": "actions", "description": format!("Run several steps in one call, then look once. Use it for predictable sequences (fill a form, open a menu and pick an item); coordinates are pixels of the last image and stay fixed for the whole call. Steps: {{\"do\": \"click\"|\"double\"|\"right\"|\"move\", x, y}} (or mark: N from elements instead of x, y), {{\"do\": \"drag\", x, y, to_x, to_y}}, {{\"do\": \"scroll\", x, y, dx, dy}}, {{\"do\": \"type\", text}}, {{\"do\": \"key\", keys}}, {{\"do\": \"wait\", ms}}. At most 20; stops at the first failing step.{AFTER}"),
         "inputSchema": schema(&json!({"steps": {"type": "array", "items": {"type": "object", "properties": {"do": {"type": "string", "enum": ["click", "double", "right", "move", "drag", "scroll", "type", "key", "wait"]}}, "required": ["do"]}}}), &["steps"])},
        {"name": "open", "description": format!("Open an app, URL, file or folder in one step and bring its window to the front, e.g. \"https://www.google.com/search?q=weather\", \"msedge\", \"notepad\", \"C:\\\\Users\\\\me\\\\report.pdf\". Faster than clicking through the Start menu or the taskbar.{AFTER}"),
         "inputSchema": schema(&json!({"target": {"type": "string", "description": "URL, app name or path"}, "args": {"type": "string", "description": "Arguments for an app (optional)"}}), &["target"])},
        {"name": "windows", "description": "List visible windows: title, app and screen rectangle.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "elements", "description": "Windows only: list the clickable controls (buttons, links, fields, tabs, menu items) of the window in front, numbered, with their centre in pixels of the last image. Click one with mark: N (click, scroll, move or an actions step) instead of reading coordinates off the image; this works without image input too. image: true also returns a fresh screenshot with a numbered box on every control.", "inputSchema": {"type": "object", "properties": {"filter": {"type": "string", "description": "Only controls whose name contains this text (case-insensitive)"}, "image": {"type": "boolean", "description": "Also return a fresh screenshot with numbered boxes on the controls (default false)"}}}},
        {"name": "cursor", "description": "Current mouse position in pixels of the last screenshot.", "inputSchema": {"type": "object", "properties": {}}}
    ])
}

pub(super) fn text(message: &str) -> Value {
    json!({"content": [{"type": "text", "text": message}]})
}

pub(super) fn failure(message: &str) -> Value {
    json!({"content": [{"type": "text", "text": message}], "isError": true})
}

pub(super) fn num(args: &Value, key: &str) -> Result<f64, String> {
    args.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("missing number {key}"))
}

pub(super) fn int(args: &Value, key: &str, default: i64) -> i64 {
    args.get(key).and_then(Value::as_i64).unwrap_or(default)
}

pub(super) fn pause() {
    std::thread::sleep(Speed::current().pause());
}

/// Moves the pointer to (x, y) along a short eased path instead of jumping there, so a person watching the
/// screen can follow what the agent does. How long it takes follows the pointer speed (`pace.rs`).
pub(super) fn glide(input: &mut Enigo, x: i32, y: i32) -> Result<(), String> {
    super::focus::clear_overlay(x, y);
    if let Ok((sx, sy)) = input.location() {
        let (dx, dy) = (f64::from(x - sx), f64::from(y - sy));
        let distance = dx.hypot(dy);
        if let (true, Some(total_ms)) = (distance >= 6.0, Speed::current().glide_ms(distance)) {
            let (steps, each) = glide_plan(total_ms);
            for i in 1..steps {
                // Smoothstep: slow start, slow arrival.
                let t = f64::from(i) / f64::from(steps);
                let e = t * t * (3.0 - 2.0 * t);
                input
                    .move_mouse(
                        sx + (dx * e).round() as i32,
                        sy + (dy * e).round() as i32,
                        Coordinate::Abs,
                    )
                    .map_err(|e| e.to_string())?;
                std::thread::sleep(each);
            }
        }
    }
    input
        .move_mouse(x, y, Coordinate::Abs)
        .map_err(|e| e.to_string())
}

/// Steps and pause per step of a glide lasting `total_ms`: about one step per 16 ms.
pub(super) fn glide_plan(total_ms: f64) -> (i32, Duration) {
    let steps = (total_ms / 16.0).round().clamp(3.0, 24.0) as i32;
    (
        steps,
        Duration::from_micros((total_ms * 1000.0 / f64::from(steps)) as u64),
    )
}

/// First characters of typed text for the live view (one line, no more than 60 characters).
pub(super) fn typed_preview(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut out: String = flat.chars().take(60).collect();
    if flat.chars().count() > 60 {
        out.push('…');
    }
    out
}

pub(super) fn key_of(name: &str) -> Result<Key, String> {
    let lower = name.trim().to_ascii_lowercase();
    Ok(match lower.as_str() {
        "ctrl" | "control" => Key::Control,
        "shift" => Key::Shift,
        "alt" | "option" => Key::Alt,
        "win" | "windows" | "super" | "cmd" | "command" | "meta" => Key::Meta,
        "enter" | "return" => Key::Return,
        "tab" => Key::Tab,
        "esc" | "escape" => Key::Escape,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "capslock" => Key::CapsLock,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        "plus" => Key::Unicode('+'),
        _ => {
            let mut chars = lower.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Key::Unicode(c),
                _ => return Err(format!("unknown key {name}")),
            }
        }
    })
}

pub(super) fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(char::from(TABLE[(n >> 18) as usize & 63]));
        out.push(char::from(TABLE[(n >> 12) as usize & 63]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[(n >> 6) as usize & 63])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[n as usize & 63])
        } else {
            '='
        });
    }
    out
}
