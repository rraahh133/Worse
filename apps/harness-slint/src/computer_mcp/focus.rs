//! Focus guard: input never lands in Harness's own window by accident. When the user writes to the agent,
//! Harness comes to the front, and a click or typed text meant for another app would go into the chat
//! instead (it would even be queued as a message). The hub passes Harness's process id in `HARNESS_UI_PID`.

use serde_json::Value;

/// Process id of the Harness app window, when the hub told us.
fn harness_pid() -> Option<u32> {
    std::env::var("HARNESS_UI_PID")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .filter(|pid| *pid != 0)
}

/// Process id of the window in front.
#[cfg(windows)]
#[allow(unsafe_code)]
fn front_pid() -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    // SAFETY: both calls only read window-manager state; a null window yields pid 0, handled below.
    let pid = unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, &mut pid);
        pid
    };
    (pid != 0).then_some(pid)
}

#[cfg(not(windows))]
fn front_pid() -> Option<u32> {
    xcap::Window::all()
        .ok()?
        .into_iter()
        .find(|w| w.is_focused().unwrap_or(false))
        .and_then(|w| w.pid().ok())
}

/// Keys that switch windows, allowed while Harness is in front (that is how the agent gets away from it).
fn switches_window(keys: &str) -> bool {
    keys.split_whitespace().all(|combo| {
        let combo = combo.to_ascii_lowercase();
        combo == "alt+tab"
            || combo == "alt+shift+tab"
            || combo == "alt+esc"
            || ["win", "meta", "super", "cmd"]
                .iter()
                .any(|m| combo == *m || combo.starts_with(&format!("{m}+")))
    })
}

/// Whether `tool` with `args` is input that needs another app in front.
fn is_input(tool: &str, args: &Value) -> bool {
    match tool {
        "click" | "double" | "right" | "drag" | "scroll" | "type" => true,
        "key" => !switches_window(args.get("keys").and_then(Value::as_str).unwrap_or_default()),
        _ => false,
    }
}

/// Refuses `tool` when Harness's own window is in front, unless the call says `allow_harness: true`.
pub(super) fn guard(tool: &str, args: &Value, call: &Value) -> Result<(), String> {
    if !is_input(tool, args) || call.get("allow_harness").and_then(Value::as_bool) == Some(true) {
        return Ok(());
    }
    let (Some(harness), Some(front)) = (harness_pid(), front_pid()) else {
        return Ok(());
    };
    if harness != front {
        return Ok(());
    }
    Err("Harness itself is in front (the user probably just wrote to you), so this input would land in \
         the Harness chat. Bring the target app forward first: `open` it, or press alt+tab, then look \
         again. Pass allow_harness: true only when you mean to control Harness."
        .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn window_switching_keys_pass_the_guard() {
        assert!(switches_window("alt+tab"));
        assert!(switches_window("win+r"));
        assert!(switches_window("win"));
        assert!(!switches_window("ctrl+v"));
        assert!(!switches_window("alt+tab enter"));
        assert!(!is_input("key", &json!({"keys": "alt+tab"})));
        assert!(is_input("key", &json!({"keys": "enter"})));
        assert!(is_input("type", &json!({"text": "x"})));
        assert!(!is_input("wait", &json!({"ms": 10})));
        assert!(!is_input("move", &json!({"x": 1, "y": 1})));
    }
}
