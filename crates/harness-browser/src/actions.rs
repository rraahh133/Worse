//! What can be done on one attached page: navigation, reading, real mouse and keyboard input.

use std::time::Duration;

use serde_json::{json, Value};

use crate::cdp::Cdp;
use crate::js;
use crate::keys;

/// Longest wait for a page to finish loading after a navigation or a click.
const LOAD_TIMEOUT: Duration = Duration::from_secs(15);

pub struct Page<'a> {
    pub cdp: &'a Cdp,
    pub session: &'a str,
}

/// Adds `https://` to a bare host (`example.com/path`).
#[must_use]
pub fn normalize_url(url: &str) -> String {
    let url = url.trim();
    let has_scheme = url.contains("://")
        || [
            "about:",
            "data:",
            "file:",
            "chrome:",
            "edge:",
            "javascript:",
        ]
        .iter()
        .any(|s| url.starts_with(s));
    if has_scheme {
        url.to_owned()
    } else if url.starts_with("localhost") || url.starts_with("127.0.0.1") {
        format!("http://{url}")
    } else {
        format!("https://{url}")
    }
}

impl Page<'_> {
    async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        self.cdp.call(method, params, Some(self.session)).await
    }

    /// Evaluates `expression` and returns its value (promises awaited).
    ///
    /// # Errors
    /// The script threw, or the page is gone.
    pub async fn eval(&self, expression: &str) -> Result<Value, String> {
        let result = self
            .call(
                "Runtime.evaluate",
                json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
            )
            .await?;
        if let Some(error) = result.get("exceptionDetails") {
            let text = error
                .pointer("/exception/description")
                .or_else(|| error.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("script error");
            return Err(text.to_owned());
        }
        Ok(result
            .pointer("/result/value")
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// Waits until the document finished loading (or the timeout passed; slow pages stay usable).
    pub async fn settle(&self) {
        let deadline = tokio::time::Instant::now() + LOAD_TIMEOUT;
        tokio::time::sleep(Duration::from_millis(250)).await;
        while tokio::time::Instant::now() < deadline {
            if let Ok(Value::String(state)) = self.eval("document.readyState").await {
                if state == "complete" {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    /// # Errors
    /// The URL could not be loaded.
    pub async fn navigate(&self, url: &str) -> Result<(), String> {
        let result = self
            .call("Page.navigate", json!({"url": normalize_url(url)}))
            .await?;
        if let Some(error) = result
            .get("errorText")
            .and_then(Value::as_str)
            .filter(|e| !e.is_empty())
        {
            return Err(format!("could not open {url}: {error}"));
        }
        self.settle().await;
        Ok(())
    }

    /// `(title, url)` of the page.
    pub async fn location(&self) -> (String, String) {
        let value = self
            .eval("JSON.stringify([document.title, location.href])")
            .await
            .ok()
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
            });
        let field = |i: usize| {
            value
                .as_ref()
                .and_then(|v| v.get(i))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        (field(0), field(1))
    }

    /// # Errors
    /// The page is gone.
    pub async fn snapshot(&self) -> Result<Value, String> {
        let text = self.eval(js::SNAPSHOT).await?;
        text.as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .ok_or_else(|| "the page could not be read".into())
    }

    /// Centre of element `reference` (scrolled into view), viewport CSS px.
    ///
    /// # Errors
    /// No such element (the page changed since the last snapshot).
    pub async fn locate(&self, reference: u32) -> Result<(f64, f64), String> {
        let value = self.eval(&js::with_ref(js::LOCATE, reference)).await?;
        let point = value
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .ok_or_else(|| {
                format!("element [{reference}] is not on the page any more; take a new snapshot")
            })?;
        Ok((
            point.get("x").and_then(Value::as_f64).unwrap_or(0.0),
            point.get("y").and_then(Value::as_f64).unwrap_or(0.0),
        ))
    }

    /// A real mouse event at (`x`, `y`) viewport CSS px. `kind`: `mouseMoved` / `mousePressed` /
    /// `mouseReleased`; `button`: `none` / `left` / `middle` / `right`.
    ///
    /// # Errors
    /// The page is gone.
    pub async fn mouse(
        &self,
        kind: &str,
        x: f64,
        y: f64,
        button: &str,
        clicks: u32,
    ) -> Result<(), String> {
        let buttons = match (kind, button) {
            ("mouseReleased", _) | (_, "none") => 0,
            (_, "right") => 2,
            (_, "middle") => 4,
            _ => 1,
        };
        self.call(
            "Input.dispatchMouseEvent",
            json!({"type": kind, "x": x, "y": y, "button": button, "buttons": buttons, "clickCount": clicks}),
        )
        .await
        .map(|_| ())
    }

    /// Moves there, presses and releases.
    ///
    /// # Errors
    /// The page is gone.
    pub async fn click_at(&self, x: f64, y: f64, button: &str, clicks: u32) -> Result<(), String> {
        self.mouse("mouseMoved", x, y, "none", 0).await?;
        for n in 1..=clicks.max(1) {
            self.mouse("mousePressed", x, y, button, n).await?;
            self.mouse("mouseReleased", x, y, button, n).await?;
        }
        Ok(())
    }

    /// # Errors
    /// The page is gone.
    pub async fn wheel(&self, x: f64, y: f64, dx: f64, dy: f64) -> Result<(), String> {
        self.call(
            "Input.dispatchMouseEvent",
            json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy}),
        )
        .await
        .map(|_| ())
    }

    /// Types `text` into the focused element.
    ///
    /// # Errors
    /// The page is gone.
    pub async fn insert_text(&self, text: &str) -> Result<(), String> {
        self.call("Input.insertText", json!({"text": text}))
            .await
            .map(|_| ())
    }

    /// Presses a key or combination (`Enter`, `Control+a`, `Shift+Tab`, `x`).
    ///
    /// # Errors
    /// Unknown key, or the page is gone.
    pub async fn press(&self, combo: &str) -> Result<(), String> {
        let (key, modifiers) = keys::parse(combo)?;
        self.key(&key, modifiers).await
    }

    /// Key down + up for one parsed key.
    ///
    /// # Errors
    /// The page is gone.
    pub async fn key(&self, key: &keys::Key, modifiers: u32) -> Result<(), String> {
        // Text is only produced without Ctrl / Alt / Meta (those are shortcuts).
        let text = key
            .text
            .as_ref()
            .filter(|_| modifiers & (keys::ALT | keys::CTRL | keys::META) == 0);
        let mut down = json!({
            "type": if text.is_some() { "keyDown" } else { "rawKeyDown" },
            "key": key.value, "code": key.code, "windowsVirtualKeyCode": key.vk,
            "nativeVirtualKeyCode": key.vk, "modifiers": modifiers,
        });
        if let Some(text) = text {
            down["text"] = json!(text);
            down["unmodifiedText"] = json!(text);
        }
        self.call("Input.dispatchKeyEvent", down).await?;
        self.call(
            "Input.dispatchKeyEvent",
            json!({"type": "keyUp", "key": key.value, "code": key.code,
                "windowsVirtualKeyCode": key.vk, "nativeVirtualKeyCode": key.vk, "modifiers": modifiers}),
        )
        .await
        .map(|_| ())
    }

    /// JPEG of the visible part of the page, base64.
    ///
    /// # Errors
    /// The page is gone.
    pub async fn screenshot(&self) -> Result<String, String> {
        let result = self
            .call(
                "Page.captureScreenshot",
                json!({"format": "jpeg", "quality": 70}),
            )
            .await?;
        result
            .get("data")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| "no screenshot".into())
    }

    /// `back` / `forward` / `reload`.
    ///
    /// # Errors
    /// The page is gone.
    pub async fn history(&self, how: &str) -> Result<(), String> {
        match how {
            "reload" => {
                self.call("Page.reload", json!({})).await?;
            }
            "back" => {
                self.eval("history.back()").await?;
            }
            _ => {
                self.eval("history.forward()").await?;
            }
        }
        self.settle().await;
        Ok(())
    }

    /// Viewport size in CSS px.
    pub async fn viewport(&self) -> (f64, f64) {
        let value = self
            .eval("JSON.stringify([innerWidth, innerHeight])")
            .await
            .ok()
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
            });
        let side = |i: usize, fallback: u32| {
            value
                .as_ref()
                .and_then(|v| v.get(i))
                .and_then(Value::as_f64)
                .unwrap_or(f64::from(fallback))
        };
        (
            side(0, crate::launch::VIEWPORT.0),
            side(1, crate::launch::VIEWPORT.1),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_url;

    #[test]
    fn bare_hosts_get_a_scheme() {
        assert_eq!(normalize_url("example.com/a"), "https://example.com/a");
        assert_eq!(normalize_url("localhost:3000"), "http://localhost:3000");
        assert_eq!(normalize_url("http://x.y"), "http://x.y");
        assert_eq!(normalize_url("about:blank"), "about:blank");
    }
}
