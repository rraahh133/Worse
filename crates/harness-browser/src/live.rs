//! Live view feed for the app's Browser widget: streams the active tab (`DevTools` screencast) and forwards the
//! user's mouse, wheel and keys to it. Runs on its own thread; knows nothing about the UI toolkit.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::actions::Page;
use crate::cdp::Events;
use crate::keys;
use crate::page::{active_id, last_action, Browser};

/// What the widget sends.
#[derive(Debug, Clone)]
pub enum Input {
    /// `kind`: `down` / `up` / `move`; `x`, `y`: 0..1 of the picture; `button`: 0 left, 1 middle, 2 right.
    Mouse {
        kind: String,
        x: f64,
        y: f64,
        button: u8,
        clicks: u32,
    },
    /// Wheel at (`x`, `y`, 0..1) by (`dx`, `dy`) CSS px.
    Wheel {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    /// A key press as the UI toolkit reports it: the text (special keys use Slint's private-use characters).
    Key {
        text: String,
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
    },
    /// Text typed at once (a paste from the user's clipboard).
    Text(String),
    Navigate(String),
    /// `back` / `forward` / `reload`.
    History(String),
    NewTab,
}

/// What the widget shows.
#[derive(Debug, Clone)]
pub enum Update {
    /// One JPEG frame of the active tab.
    Frame(Vec<u8>),
    Location {
        title: String,
        url: String,
    },
    /// Empty when everything works.
    Status(String),
    /// The last thing an agent did (`seq` changes with every action).
    Caption {
        seq: String,
        text: String,
    },
}

pub struct Live {
    tx: mpsc::UnboundedSender<Input>,
    visible: Arc<AtomicBool>,
}

impl Live {
    pub fn send(&self, input: Input) {
        let _ = self.tx.send(input);
    }

    /// The widget is on screen: start (or stop) streaming.
    pub fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::SeqCst);
    }
}

/// Starts the feed thread; `sink` receives updates on that thread.
pub fn start(home: PathBuf, sink: impl Fn(Update) + Send + 'static) -> Live {
    let (tx, rx) = mpsc::unbounded_channel();
    let visible = Arc::new(AtomicBool::new(false));
    let shown = Arc::clone(&visible);
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        runtime.block_on(feed(home, rx, shown, sink));
    });
    Live { tx, visible }
}

const TICK: Duration = Duration::from_millis(400);

async fn feed(
    home: PathBuf,
    mut inputs: mpsc::UnboundedReceiver<Input>,
    visible: Arc<AtomicBool>,
    sink: impl Fn(Update),
) {
    let mut caption = String::new();
    loop {
        while !visible.load(Ordering::SeqCst) {
            tokio::time::sleep(TICK).await;
            while inputs.try_recv().is_ok() {}
        }
        sink(Update::Status("Starting the browser…".into()));
        let (browser, mut events) = match Browser::open(&home).await {
            Ok(opened) => opened,
            Err(error) => {
                sink(Update::Status(error));
                tokio::time::sleep(Duration::from_secs(4)).await;
                continue;
            }
        };
        let _ = browser
            .cdp
            .call("Target.setDiscoverTargets", json!({"discover": true}), None)
            .await;
        // One tab after the other, until the browser goes away or the widget is hidden.
        while visible.load(Ordering::SeqCst) && !browser.cdp.closed() {
            let tab = match browser.active().await {
                Ok(tab) => tab,
                Err(error) => {
                    sink(Update::Status(error));
                    break;
                }
            };
            let Ok(session) = browser.attach(&tab.id).await else {
                tokio::time::sleep(TICK).await;
                continue;
            };
            sink(Update::Location {
                title: tab.title.clone(),
                url: tab.url.clone(),
            });
            let _ = browser
                .cdp
                .call(
                    "Page.startScreencast",
                    json!({"format": "jpeg", "quality": 72, "maxWidth": 1600, "maxHeight": 1100}),
                    Some(&session),
                )
                .await;
            sink(Update::Status(String::new()));
            let mut stream = Stream {
                browser: &browser,
                session: &session,
                tab: &tab.id,
                size: (
                    f64::from(crate::launch::VIEWPORT.0),
                    f64::from(crate::launch::VIEWPORT.1),
                ),
            };
            stream
                .run(
                    &home,
                    &mut events,
                    &mut inputs,
                    &visible,
                    &mut caption,
                    &sink,
                )
                .await;
            let _ = browser
                .cdp
                .call("Page.stopScreencast", json!({}), Some(&session))
                .await;
            browser.detach(&session).await;
        }
    }
}

struct Stream<'a> {
    browser: &'a Browser,
    session: &'a str,
    tab: &'a str,
    /// Viewport of the page in CSS px (from the frame metadata).
    size: (f64, f64),
}

impl Stream<'_> {
    /// Streams one tab until it is closed, another tab becomes active, or the widget is hidden.
    async fn run(
        &mut self,
        home: &Path,
        events: &mut Events,
        inputs: &mut mpsc::UnboundedReceiver<Input>,
        visible: &AtomicBool,
        caption: &mut String,
        sink: &impl Fn(Update),
    ) {
        let mut tick = tokio::time::interval(TICK);
        loop {
            tokio::select! {
                event = events.recv() => {
                    let Some(event) = event else { return };
                    if !self.event(&event, sink).await {
                        return;
                    }
                }
                input = inputs.recv() => {
                    let Some(input) = input else { return };
                    if !self.input(input).await {
                        return;
                    }
                }
                _ = tick.tick() => {
                    if !visible.load(Ordering::SeqCst) || self.browser.cdp.closed() {
                        return;
                    }
                    if active_id(home).is_some_and(|id| id != self.tab) {
                        return;
                    }
                    if let Some((seq, text)) = last_action(home) {
                        if *caption != seq {
                            caption.clone_from(&seq);
                            sink(Update::Caption { seq, text });
                        }
                    }
                }
            }
        }
    }

    /// Handles one browser event; false when this tab's stream ends.
    async fn event(&mut self, event: &Value, sink: &impl Fn(Update)) -> bool {
        let params = event.get("params").cloned().unwrap_or(Value::Null);
        let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        match event.get("method").and_then(Value::as_str).unwrap_or("") {
            "Page.screencastFrame" => {
                if event.get("sessionId").and_then(Value::as_str) != Some(self.session) {
                    return true;
                }
                let _ = self
                    .browser
                    .cdp
                    .call(
                        "Page.screencastFrameAck",
                        json!({"sessionId": params.get("sessionId")}),
                        Some(self.session),
                    )
                    .await;
                if let Some(meta) = params.get("metadata") {
                    let w = meta
                        .get("deviceWidth")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0);
                    let h = meta
                        .get("deviceHeight")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0);
                    if w > 0.0 && h > 0.0 {
                        self.size = (w, h);
                    }
                }
                if let Ok(jpeg) =
                    base64::engine::general_purpose::STANDARD.decode(text(&params, "data"))
                {
                    sink(Update::Frame(jpeg));
                }
                true
            }
            "Target.targetInfoChanged" => {
                let info = params.get("targetInfo").cloned().unwrap_or(Value::Null);
                if text(&info, "targetId") == self.tab {
                    sink(Update::Location {
                        title: text(&info, "title"),
                        url: text(&info, "url"),
                    });
                }
                true
            }
            "Target.targetDestroyed" => text(&params, "targetId") != self.tab,
            "Target.detachedFromTarget" => text(&params, "sessionId") != self.session,
            _ => true,
        }
    }

    /// Forwards one user input; false when the stream should move to another tab.
    async fn input(&mut self, input: Input) -> bool {
        let page = Page {
            cdp: &self.browser.cdp,
            session: self.session,
        };
        let (w, h) = self.size;
        match input {
            Input::Mouse {
                kind,
                x,
                y,
                button,
                clicks,
            } => {
                let button = match button {
                    1 => "middle",
                    2 => "right",
                    _ => "left",
                };
                let (kind, button) = match kind.as_str() {
                    "down" => ("mousePressed", button),
                    "up" => ("mouseReleased", button),
                    _ => ("mouseMoved", "none"),
                };
                let _ = page.mouse(kind, x * w, y * h, button, clicks).await;
            }
            Input::Wheel { x, y, dx, dy } => {
                let _ = page.wheel(x * w, y * h, dx, dy).await;
            }
            Input::Key {
                text,
                ctrl,
                alt,
                shift,
                meta,
            } => {
                let modifiers = [
                    (alt, keys::ALT),
                    (ctrl, keys::CTRL),
                    (meta, keys::META),
                    (shift, keys::SHIFT),
                ]
                .into_iter()
                .filter(|(on, _)| *on)
                .fold(0, |all, (_, bit)| all | bit);
                key_input(&page, &text, modifiers).await;
            }
            Input::Text(text) => {
                let _ = page.insert_text(&text).await;
            }
            Input::Navigate(url) => {
                let url = crate::actions::normalize_url(&url);
                let _ = page
                    .cdp
                    .call("Page.navigate", json!({"url": url}), Some(self.session))
                    .await;
            }
            Input::History(how) => {
                let _ = match how.as_str() {
                    "reload" => {
                        page.cdp
                            .call("Page.reload", json!({}), Some(self.session))
                            .await
                    }
                    "back" => page.eval("history.back()").await,
                    _ => page.eval("history.forward()").await,
                };
            }
            Input::NewTab => {
                return self.browser.new_tab("about:blank").await.is_err();
            }
        }
        true
    }
}

async fn key_input(page: &Page<'_>, text: &str, modifiers: u32) {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.clone().next()) else {
        // Several characters at once (input method): plain text.
        if !text.is_empty() {
            let _ = page.insert_text(text).await;
        }
        return;
    };
    if let Some(name) = keys::slint_special(c) {
        if let Ok((key, _)) = keys::parse(name) {
            let _ = page.key(&key, modifiers).await;
        }
        return;
    }
    // Modifier keys alone and other private-use keys (F1…) are not forwarded.
    if c.is_control() || ('\u{E000}'..='\u{F8FF}').contains(&c) {
        return;
    }
    let _ = page.key(&keys::char_key(c), modifiers).await;
}
