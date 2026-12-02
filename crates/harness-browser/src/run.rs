//! The browser tools themselves.

use std::fmt::Write as _;
use std::time::Duration;

use serde_json::{json, Value};

use crate::actions::Page;
use crate::mcp::{success, Server};
use crate::page::note_action;

/// Page text returned per snapshot.
const TEXT_CHARS: usize = 8000;

fn text_arg<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

fn ref_arg(args: &Value) -> Option<u32> {
    args.get("ref")
        .and_then(Value::as_u64)
        .and_then(|r| u32::try_from(r).ok())
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Snapshot JSON → the text the agent reads.
pub(crate) fn render_snapshot(snapshot: &Value, offset: usize) -> String {
    let field = |k: &str| snapshot.get(k).and_then(Value::as_str).unwrap_or("");
    let num = |k: &str| snapshot.get(k).and_then(Value::as_i64).unwrap_or(0);
    let mut out = format!("{}\n{}\n", field("title"), field("url"));
    let _ = writeln!(
        out,
        "Scrolled to {} of {} px (viewport {} px)",
        num("scrollY"),
        num("height"),
        num("viewport")
    );
    out.push_str("\nElements:\n");
    let elements = snapshot
        .get("elements")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if elements.is_empty() {
        out.push_str("(none visible)\n");
    }
    for e in elements {
        let _ = writeln!(out, "{}", e.as_str().unwrap_or(""));
    }
    let text: Vec<char> = field("text").chars().collect();
    let start = offset.min(text.len());
    let end = (start + TEXT_CHARS).min(text.len());
    let _ = writeln!(
        out,
        "\nPage text ({start}..{end} of {} characters):",
        text.len()
    );
    out.extend(&text[start..end]);
    if end < text.len() {
        let _ = write!(
            out,
            "\n… more text: call browser_snapshot with text_offset {end}"
        );
    }
    out
}

impl Server {
    #[allow(clippy::too_many_lines)] // one arm per tool
    pub(crate) async fn run(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        if name == "browser_tabs" {
            return self.tabs(args).await;
        }
        if name == "browser_network" {
            return crate::net_tools::run(&self.home, args);
        }
        let session = self.session().await?;
        let page = Page {
            cdp: self.cdp()?,
            session: &session,
        };
        let home = self.home.clone();
        let note = |text: String| note_action(&home, &text);
        match name {
            "browser_navigate" => {
                let url = text_arg(args, "url");
                if url.is_empty() {
                    return Err("url is empty".into());
                }
                note(format!("open {url}"));
                page.navigate(url).await?;
                let (title, url) = page.location().await;
                Ok(success(&format!("Opened {title}\n{url}")))
            }
            "browser_snapshot" => {
                note("read the page".into());
                let offset = args
                    .get("text_offset")
                    .and_then(Value::as_u64)
                    .and_then(|o| usize::try_from(o).ok())
                    .unwrap_or(0);
                Ok(success(&render_snapshot(&page.snapshot().await?, offset)))
            }
            "browser_click" => {
                let button = match text_arg(args, "button") {
                    "" => "left",
                    b => b,
                };
                let clicks = if flag(args, "double") { 2 } else { 1 };
                let (x, y, what) = if let Some(reference) = ref_arg(args) {
                    let (x, y) = page.locate(reference).await?;
                    (x, y, format!("[{reference}]"))
                } else {
                    let x = args.get("x").and_then(Value::as_f64);
                    let y = args.get("y").and_then(Value::as_f64);
                    let (Some(x), Some(y)) = (x, y) else {
                        return Err("give ref, or x and y".into());
                    };
                    (x, y, format!("({x:.0}, {y:.0})"))
                };
                note(format!("click {what}"));
                page.click_at(x, y, button, clicks).await?;
                page.settle().await;
                let (title, url) = page.location().await;
                Ok(success(&format!("Clicked {what}. Page: {title}\n{url}")))
            }
            "browser_type" => {
                let text = args.get("text").and_then(Value::as_str).unwrap_or("");
                if let Some(reference) = ref_arg(args) {
                    let (x, y) = page.locate(reference).await?;
                    page.click_at(x, y, "left", 1).await?;
                    if !flag(args, "append") {
                        page.eval(&crate::js::with_ref(crate::js::FOCUS_SELECT, reference))
                            .await?;
                    }
                }
                note(format!("type {}", preview(text)));
                page.insert_text(text).await?;
                if flag(args, "submit") {
                    page.press("Enter").await?;
                    page.settle().await;
                }
                Ok(success(&format!(
                    "Typed {} characters",
                    text.chars().count()
                )))
            }
            "browser_select" => {
                let reference = ref_arg(args).ok_or("ref is required")?;
                let value = text_arg(args, "value");
                note(format!("choose {}", preview(value)));
                page.locate(reference).await?;
                let script = crate::js::with_ref(crate::js::SELECT_OPTION, reference)
                    .replace("VALUE", &json!(value).to_string());
                match page.eval(&script).await? {
                    Value::String(e) if !e.is_empty() => Err(e),
                    _ => Ok(success(&format!("Selected {value}"))),
                }
            }
            "browser_press" => {
                let key = text_arg(args, "key");
                note(format!("press {key}"));
                page.press(key).await?;
                page.settle().await;
                Ok(success(&format!("Pressed {key}")))
            }
            "browser_scroll" => {
                if let Some(reference) = ref_arg(args) {
                    page.locate(reference).await?;
                    note(format!("scroll to [{reference}]"));
                    return Ok(success(&format!("Scrolled [{reference}] into view")));
                }
                let (w, h) = page.viewport().await;
                let screens = args
                    .get("screens")
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0)
                    .clamp(0.1, 20.0);
                let sign = if text_arg(args, "direction") == "up" {
                    -1.0
                } else {
                    1.0
                };
                note(format!("scroll {}", if sign < 0.0 { "up" } else { "down" }));
                page.wheel(w / 2.0, h / 2.0, 0.0, sign * screens * h * 0.85)
                    .await?;
                tokio::time::sleep(Duration::from_millis(300)).await;
                Ok(success("Scrolled"))
            }
            "browser_history" => {
                let action = text_arg(args, "action");
                note(action.to_owned());
                page.history(action).await?;
                let (title, url) = page.location().await;
                Ok(success(&format!("{title}\n{url}")))
            }
            "browser_screenshot" => {
                note("look at the page".into());
                let data = page.screenshot().await?;
                let (title, url) = page.location().await;
                Ok(json!({"content": [
                    {"type": "image", "data": data, "mimeType": "image/jpeg"},
                    {"type": "text", "text": format!("{title}\n{url}")}
                ]}))
            }
            "browser_wait" => {
                let wanted = text_arg(args, "text");
                let seconds = args
                    .get("seconds")
                    .and_then(Value::as_f64)
                    .unwrap_or(10.0)
                    .clamp(0.5, 60.0);
                let deadline = tokio::time::Instant::now() + Duration::from_secs_f64(seconds);
                if wanted.is_empty() {
                    tokio::time::sleep_until(deadline).await;
                    return Ok(success("Waited"));
                }
                let probe = format!(
                    "document.body ? document.body.innerText.includes({}) : false",
                    json!(wanted)
                );
                while tokio::time::Instant::now() < deadline {
                    if page.eval(&probe).await? == Value::Bool(true) {
                        return Ok(success(&format!("\"{wanted}\" is on the page")));
                    }
                    tokio::time::sleep(Duration::from_millis(400)).await;
                }
                Err(format!("\"{wanted}\" did not appear within {seconds:.0} s"))
            }
            other => Err(format!("unknown tool {other}")),
        }
    }

    async fn tabs(&mut self, args: &Value) -> Result<Value, String> {
        let action = text_arg(args, "action");
        let home = self.home.clone();
        let browser = self.browser().await?;
        let message = match action {
            "new" => {
                let url = match text_arg(args, "url") {
                    "" => "about:blank".to_owned(),
                    u => crate::actions::normalize_url(u),
                };
                let tab = browser.new_tab(&url).await?;
                note_action(&home, &format!("new tab {url}"));
                format!("Opened tab {} ({url}); it is now the active tab", tab.id)
            }
            "select" => {
                let tab = browser.select(text_arg(args, "id")).await?;
                note_action(&home, &format!("switch to {}", tab.title));
                format!("Active tab: {} — {}", tab.title, tab.url)
            }
            "close" => {
                browser.close(text_arg(args, "id")).await?;
                "Closed".to_owned()
            }
            _ => {
                let active = crate::page::active_id(&home);
                let mut out = String::new();
                for tab in browser.tabs().await? {
                    let mark = if Some(&tab.id) == active.as_ref() {
                        "* "
                    } else {
                        "  "
                    };
                    let _ = writeln!(out, "{mark}{} {} — {}", tab.id, tab.title, tab.url);
                }
                if out.is_empty() {
                    out.push_str("No tabs open");
                }
                return Ok(success(&out));
            }
        };
        self.reset_page();
        Ok(success(&message))
    }
}

fn preview(text: &str) -> String {
    let short: String = text.chars().take(40).collect();
    if short.len() < text.len() {
        format!("\"{short}…\"")
    } else {
        format!("\"{short}\"")
    }
}

#[cfg(test)]
mod tests {
    use super::render_snapshot;
    use serde_json::json;

    #[test]
    fn snapshot_text_pages() {
        let long: String = "x".repeat(9000);
        let snap = json!({"title": "T", "url": "u", "elements": ["[1] link \"a\""], "text": long});
        let first = render_snapshot(&snap, 0);
        assert!(first.contains("[1] link"));
        assert!(first.contains("text_offset 8000"));
        let rest = render_snapshot(&snap, 8000);
        assert!(rest.contains("8000..9000 of 9000"));
    }
}
