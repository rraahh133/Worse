//! Live view feed for the app's Browser widget: streams the active tab (`DevTools` screencast) and forwards the
//! user's mouse, wheel and keys to it. Runs on its own thread; knows nothing about the UI toolkit.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::actions::Page;
use crate::cdp::Events;
use crate::keys;
use crate::page::{active_id, last_action, Browser};

pub use crate::live_types::{Input, Update};

/// State the widget sets and the feed thread reads.
#[derive(Default)]
struct Shared {
    visible: AtomicBool,
    /// Wanted page viewport in CSS px, `width << 32 | height`; 0 = the browser's own.
    viewport: AtomicU64,
}

pub struct Live {
    tx: mpsc::UnboundedSender<Input>,
    shared: Arc<Shared>,
}

impl Live {
    pub fn send(&self, input: Input) {
        let _ = self.tx.send(input);
    }

    /// The widget is on screen: start (or stop) streaming.
    pub fn set_visible(&self, visible: bool) {
        self.shared.visible.store(visible, Ordering::SeqCst);
    }

    /// The widget's page area changed size: the page is laid out for it (no black bars).
    pub fn set_viewport(&self, width: u32, height: u32) {
        let (w, h) = (
            u64::from(width.clamp(320, 3840)),
            u64::from(height.clamp(240, 2160)),
        );
        self.shared.viewport.store(w << 32 | h, Ordering::SeqCst);
    }
}

/// Starts the feed thread; `sink` receives updates on that thread.
pub fn start(home: PathBuf, sink: impl Fn(Update) + Send + 'static) -> Live {
    let (tx, rx) = mpsc::unbounded_channel();
    let visible = Arc::new(Shared::default());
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
    Live {
        tx,
        shared: visible,
    }
}

const TICK: Duration = Duration::from_millis(400);
/// No frame for this long: bring the tab to the front again.
const STALL: Duration = Duration::from_secs(2);

async fn feed(
    home: PathBuf,
    mut inputs: mpsc::UnboundedReceiver<Input>,
    shared: Arc<Shared>,
    sink: impl Fn(Update),
) {
    let mut caption = String::new();
    loop {
        while !shared.visible.load(Ordering::SeqCst) {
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
        while shared.visible.load(Ordering::SeqCst) && !browser.cdp.closed() {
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
                quiet: Instant::now(),
                viewport: 0,
            };
            stream
                .run(
                    &home,
                    &mut events,
                    &mut inputs,
                    &shared,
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
    /// Last frame or last bring-to-front.
    quiet: Instant,
    /// Viewport applied to the page (`Shared::viewport`).
    viewport: u64,
}

impl Stream<'_> {
    /// Streams one tab until it is closed, another tab becomes active, or the widget is hidden.
    async fn run(
        &mut self,
        home: &Path,
        events: &mut Events,
        inputs: &mut mpsc::UnboundedReceiver<Input>,
        shared: &Shared,
        caption: &mut String,
        sink: &impl Fn(Update),
    ) {
        self.front().await;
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
                    if !shared.visible.load(Ordering::SeqCst) || self.browser.cdp.closed() {
                        return;
                    }
                    if active_id(home).is_some_and(|id| id != self.tab) {
                        return;
                    }
                    let want = shared.viewport.load(Ordering::SeqCst);
                    if want != self.viewport {
                        self.viewport = want;
                        self.fit(want).await;
                    }
                    if self.quiet.elapsed() > STALL {
                        self.front().await;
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

    /// Keeps the streamed tab in front: a hidden tab sends no screencast frames.
    async fn front(&mut self) {
        self.quiet = Instant::now();
        let call = self
            .browser
            .cdp
            .call("Page.bringToFront", json!({}), Some(self.session));
        let _ = call.await;
    }

    /// Lays the page out for the widget's size (the override ends with this session).
    async fn fit(&self, want: u64) {
        let (w, h) = (want >> 32, want & 0xffff_ffff);
        let metrics = json!({"width": w, "height": h, "deviceScaleFactor": 0, "mobile": false});
        let call = self.browser.cdp.call(
            "Emulation.setDeviceMetricsOverride",
            metrics,
            Some(self.session),
        );
        let _ = call.await;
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
                self.quiet = Instant::now();
                if let Some(meta) = params.get("metadata") {
                    let dim = |k: &str| meta.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                    let (w, h) = (dim("deviceWidth"), dim("deviceHeight"));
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
            // 修复：网页弹出的新标签页会抢走前台，当前标签页被隐藏后不再推送画面，小组件卡住。
            "Target.targetCreated" => {
                self.front().await;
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
                keys::send(&page, &text, modifiers).await;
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
