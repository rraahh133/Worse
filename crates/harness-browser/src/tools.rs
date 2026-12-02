//! Tool list of the harness-browser MCP server.

use serde_json::{json, Value};

/// Server instructions sent with `initialize`.
pub const INSTRUCTIONS: &str = "Harness browser: a browser of its own (separate profile, runs in the background) that the \
user watches live in Harness's Browser widget. Use it for web tasks instead of computer use: it never moves the user's \
mouse or types into their apps. Workflow: browser_navigate, then browser_snapshot to get the numbered [ref] of every \
button, link and field, then browser_click / browser_type / browser_select with that ref; take a new snapshot after the \
page changes. browser_screenshot shows what the page looks like. If a site needs the user to sign in, ask them to do it \
in the Browser widget. browser_network shows every HTTP request the browser made (headers, cookies, bodies) for \
API analysis; the bodies and cookies are the user's, so quote only what the task needs.";

fn tool(name: &str, description: &str, properties: &Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": properties, "required": required}
    })
}

#[must_use]
pub fn list() -> Value {
    let reference =
        json!({"type": "integer", "description": "Element ref from the last browser_snapshot"});
    json!([
        tool(
            "browser_navigate",
            "Open a URL in the active tab and wait for it to load.",
            &json!({"url": {"type": "string", "description": "Address; https:// is added when missing"}}),
            &["url"],
        ),
        tool(
            "browser_snapshot",
            "Read the active tab: title, URL, every visible interactive element with its [ref], and the page text \
             (8000 characters from text_offset).",
            &json!({"text_offset": {"type": "integer", "description": "Where the page text starts (default 0)"}}),
            &[],
        ),
        tool(
            "browser_click",
            "Click an element by ref (preferred), or a point of the viewport in CSS pixels.",
            &json!({
                "ref": reference,
                "x": {"type": "number"}, "y": {"type": "number"},
                "button": {"type": "string", "enum": ["left", "right", "middle"]},
                "double": {"type": "boolean"}
            }),
            &[],
        ),
        tool(
            "browser_type",
            "Type text into an element (by ref; replaces its content unless append is true) or into the focused \
             element. submit presses Enter afterwards.",
            &json!({
                "text": {"type": "string"}, "ref": reference,
                "submit": {"type": "boolean"}, "append": {"type": "boolean"}
            }),
            &["text"],
        ),
        tool(
            "browser_select",
            "Choose an option of a <select> element by its value or visible text.",
            &json!({"ref": reference, "value": {"type": "string"}}),
            &["ref", "value"],
        ),
        tool(
            "browser_press",
            "Press a key or combination: Enter, Tab, Escape, Backspace, ArrowDown, PageDown, Control+a, Shift+Tab …",
            &json!({"key": {"type": "string"}}),
            &["key"],
        ),
        tool(
            "browser_scroll",
            "Scroll the page by screens (direction up or down), or scroll an element (ref) into view.",
            &json!({
                "direction": {"type": "string", "enum": ["up", "down"]},
                "screens": {"type": "number", "description": "Default 1"},
                "ref": reference
            }),
            &[],
        ),
        tool(
            "browser_history",
            "Go back, go forward or reload the active tab.",
            &json!({"action": {"type": "string", "enum": ["back", "forward", "reload"]}}),
            &["action"],
        ),
        tool(
            "browser_screenshot",
            "Picture of the visible part of the active tab.",
            &json!({}),
            &[],
        ),
        tool(
            "browser_tabs",
            "List, open (url), switch to (id) or close (id) tabs. The active tab is the one every other tool uses \
             and the user sees.",
            &json!({
                "action": {"type": "string", "enum": ["list", "new", "select", "close"]},
                "url": {"type": "string"}, "id": {"type": "string"}
            }),
            &["action"],
        ),
        tool(
            "browser_wait",
            "Wait until text appears on the page (or just wait), up to seconds (default 10, at most 60).",
            &json!({"text": {"type": "string"}, "seconds": {"type": "number"}}),
            &[],
        ),
        crate::net_tools::definition(),
    ])
}
