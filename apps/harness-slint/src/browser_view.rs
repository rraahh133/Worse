//! Browser widget (`ui/panels/browser.slint`): the active tab of Harness's own browser, the one agents drive
//! through the `harness-browser` MCP server. `harness_browser::live` streams it on its own thread; this module
//! decodes the frames, fills `BrowserUi` and forwards the user's clicks, scrolls and keys to the page.
//! Nothing runs until the widget is on the grid.

#![allow(clippy::cast_precision_loss)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use harness_browser::live::{self, Input, Live, Update};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::ui::{AppWindow, BrowserUi};

#[derive(Default)]
struct State {
    live: Option<Live>,
    /// Asked for before `install` (the grid pushes first).
    visible: bool,
    home: Option<PathBuf>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// Starts the feed thread (idle until the widget is shown) and wires the widget's callbacks.
pub(crate) fn install(window: &AppWindow, home: &Path) {
    let weak = window.as_weak();
    // 只保留最新一帧：解码比画面慢时丢掉旧帧，不排队。
    let latest = Arc::new(AtomicU64::new(0));
    let feed = live::start(home.to_path_buf(), move |update| {
        apply(&weak, &latest, update);
    });
    let visible = STATE.with(|s| s.borrow().visible);
    feed.set_visible(visible);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.live = Some(feed);
        s.home = Some(home.to_path_buf());
    });

    let ui = window.global::<BrowserUi>();
    ui.on_navigate(|url| send(Input::Navigate(url.to_string())));
    ui.on_nav(|what| send(Input::History(what.to_string())));
    ui.on_new_tab(|| send(Input::NewTab));
    ui.on_pointer(|kind, x, y, button| {
        let clicks = u32::from(kind != "move");
        send(Input::Mouse {
            kind: kind.to_string(),
            x: f64::from(x),
            y: f64::from(y),
            button: u8::try_from(button.clamp(0, 2)).unwrap_or(0),
            clicks,
        });
    });
    ui.on_wheel(|x, y, dx, dy| {
        send(Input::Wheel {
            x: f64::from(x),
            y: f64::from(y),
            dx: f64::from(dx),
            dy: f64::from(dy),
        });
    });
    ui.on_key(|text, ctrl, alt, shift, meta| {
        send(Input::Key {
            text: text.to_string(),
            ctrl,
            alt,
            shift,
            meta,
        });
    });
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    ui.on_resize(|w, h| {
        STATE.with(|s| {
            if let Some(live) = &s.borrow().live {
                live.set_viewport(w.max(0.0).round() as u32, h.max(0.0).round() as u32);
            }
        });
    });
    ui.on_paste(|| {
        if let Some(text) = clipboard_text().filter(|t| !t.is_empty()) {
            send(Input::Text(text));
        }
    });
}

/// The widget appeared on or left the grid (`grid_layout::push`).
pub(crate) fn set_visible(visible: bool) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        // 关闭浏览器组件 = 关掉整个浏览器（所有标签页），防止页面卡住后在后台一直加载。
        // 只在“显示 → 关闭”时触发；启动时的初始 false 不会关掉代理正在用的浏览器。
        if s.visible && !visible {
            if let Some(home) = &s.home {
                harness_browser::shutdown(home.clone());
            }
        }
        s.visible = visible;
        if let Some(live) = &s.live {
            live.set_visible(visible);
        }
    });
}

fn send(input: Input) {
    STATE.with(|s| {
        if let Some(live) = &s.borrow().live {
            live.send(input);
        }
    });
}

/// Runs on the feed thread: frames are decoded here, the rest goes straight to the UI thread.
fn apply(weak: &slint::Weak<AppWindow>, latest: &Arc<AtomicU64>, update: Update) {
    let weak = weak.clone();
    match update {
        Update::Frame(jpeg) => {
            let generation = latest.fetch_add(1, Ordering::SeqCst) + 1;
            let latest = Arc::clone(latest);
            std::thread::spawn(move || {
                let Ok(image) =
                    image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg)
                else {
                    return;
                };
                let image = image.into_rgba8();
                let (w, h) = image.dimensions();
                if w == 0 || h == 0 || latest.load(Ordering::SeqCst) != generation {
                    return;
                }
                let buffer =
                    SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(image.as_raw(), w, h);
                let _ = slint::invoke_from_event_loop(move || {
                    if latest.load(Ordering::SeqCst) != generation {
                        return;
                    }
                    if let Some(window) = weak.upgrade() {
                        let ui = window.global::<BrowserUi>();
                        ui.set_ratio(h as f32 / w as f32);
                        ui.set_frame(Image::from_rgba8(buffer));
                        ui.set_has_frame(true);
                    }
                });
            });
        }
        Update::Location { title, url } => on_ui(weak, move |ui| {
            ui.set_title(title.into());
            ui.set_url(url.into());
        }),
        Update::Status(text) => on_ui(weak, move |ui| ui.set_status(text.into())),
        Update::Caption { seq, text } => on_ui(weak, move |ui| {
            ui.set_caption(text.into());
            // seq 是字符串：取哈希的低位当计数，只要每次动作都变即可。
            ui.set_caption_seq(seq_number(&seq));
        }),
    }
}

fn on_ui(weak: slint::Weak<AppWindow>, f: impl FnOnce(&BrowserUi<'_>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(window) = weak.upgrade() {
            f(&window.global::<BrowserUi>());
        }
    });
}

fn seq_number(seq: &str) -> i32 {
    seq.bytes().fold(17_i32, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(i32::from(b))
    })
}

#[cfg(windows)]
fn clipboard_text() -> Option<String> {
    clipboard_win::get_clipboard_string().ok()
}

#[cfg(not(windows))]
fn clipboard_text() -> Option<String> {
    None
}
