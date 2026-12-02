//! Network view of the Browser widget (`ui/panels/browser_net.slint`): the requests Harness's browser made,
//! read from `harness_browser::capture` (the recorder also runs here, so capture works whenever the app runs).
//! The list is rebuilt off the UI thread, only while the view is open and the log changed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use harness_browser::capture::{self, report, store};
use serde_json::Value;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::ui::{AppWindow, NetRow, NetUi};

/// Rows shown (the newest matching ones).
const SHOWN: usize = 400;
/// Body characters shown in the detail pane.
const DETAIL_CHARS: usize = 60_000;

#[derive(Default)]
struct View {
    open: bool,
    filter: String,
    /// Rebuild even when the log did not change (filter changed, cleared…).
    dirty: bool,
}

type Shared = Arc<Mutex<View>>;

/// Starts the recorder and the list refresher, and wires `NetUi`.
pub(crate) fn install(window: &AppWindow, home: &Path) {
    capture::spawn(home.to_path_buf());
    let view: Shared = Arc::default();
    let ui = window.global::<NetUi>();
    ui.set_recording(store::is_on(home));
    let weak = window.as_weak();
    let home = home.to_path_buf();
    refresher(weak.clone(), home.clone(), Arc::clone(&view));

    let v = Arc::clone(&view);
    ui.on_show(move |open| update(&v, |s| s.open = open));
    let v = Arc::clone(&view);
    ui.on_filter(move |text| update(&v, |s| s.filter = text.to_string()));
    let (h, w) = (home.clone(), weak.clone());
    ui.on_record(move |on| {
        store::set_on(&h, on);
        on_ui(&w, move |ui| ui.set_recording(on));
    });
    let (h, w, v) = (home.clone(), weak.clone(), Arc::clone(&view));
    ui.on_clear(move || {
        store::clear(&h);
        update(&v, |_| {});
        on_ui(&w, |ui| {
            ui.set_selected(-1);
            ui.set_detail(SharedString::new());
        });
    });
    let (h, w) = (home.clone(), weak.clone());
    ui.on_select(move |id| select(&w, &h, id));
    let (h, w) = (home.clone(), weak.clone());
    ui.on_copy_curl(move |id| {
        let text = store::entry(&h, u64::try_from(id).unwrap_or(0))
            .map(|e| report::curl(&h, &e))
            .unwrap_or_default();
        let note = if copy(&text) {
            "Copied as cURL"
        } else {
            "Copy failed"
        };
        on_ui(&w, move |ui| ui.set_note(note.into()));
        clear_note(&w);
    });
    let (h, w, v) = (home, weak, view);
    ui.on_export(move || {
        let filter = v.lock().map(|s| s.filter.clone()).unwrap_or_default();
        let (h, w) = (h.clone(), w.clone());
        std::thread::spawn(move || {
            let list = report::matching(&h, &filter, "", "");
            let path = export_dir(&h).join(format!("harness-capture-{}.har", stamp()));
            let note = match std::fs::write(&path, report::har(&h, &list).to_string()) {
                Ok(()) => format!("Saved {}", path.display()),
                Err(e) => format!("Export failed: {e}"),
            };
            on_ui(&w, move |ui| ui.set_note(note.into()));
        });
    });
}

fn update(view: &Shared, f: impl FnOnce(&mut View)) {
    if let Ok(mut s) = view.lock() {
        f(&mut s);
        s.dirty = true;
    }
}

fn on_ui(weak: &slint::Weak<AppWindow>, f: impl FnOnce(&NetUi<'_>) + Send + 'static) {
    let weak = weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(window) = weak.upgrade() {
            f(&window.global::<NetUi>());
        }
    });
}

fn clear_note(weak: &slint::Weak<AppWindow>) {
    let weak = weak.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        on_ui(&weak, |ui| ui.set_note(SharedString::new()));
    });
}

fn select(weak: &slint::Weak<AppWindow>, home: &Path, id: i32) {
    let weak = weak.clone();
    let home = home.to_path_buf();
    on_ui(&weak, move |ui| ui.set_selected(id));
    if id < 0 {
        return;
    }
    std::thread::spawn(move || {
        let text = store::entry(&home, u64::try_from(id).unwrap_or(0)).map_or_else(
            || "This request is no longer in the capture.".to_owned(),
            |e| report::detail(&home, &e, DETAIL_CHARS),
        );
        on_ui(&weak, move |ui| {
            if ui.get_selected() == id {
                ui.set_detail(text.into());
            }
        });
    });
}

/// Rebuilds the list while the view is open and the log (or the filter) changed.
fn refresher(weak: slint::Weak<AppWindow>, home: PathBuf, view: Shared) {
    std::thread::spawn(move || {
        let log = store::dir(&home).join("log.jsonl");
        let mut seen: Option<(u64, Option<SystemTime>)> = None;
        loop {
            std::thread::sleep(Duration::from_millis(700));
            let (open, filter, dirty) = match view.lock() {
                Ok(mut s) => {
                    let out = (s.open, s.filter.clone(), s.dirty);
                    s.dirty = false;
                    out
                }
                Err(_) => return,
            };
            if !open {
                seen = None;
                continue;
            }
            let meta = std::fs::metadata(&log).ok();
            let now = meta.map(|m| (m.len(), m.modified().ok()));
            if !dirty && now == seen {
                continue;
            }
            seen = now;
            let list = report::matching(&home, &filter, "", "");
            let total = i32::try_from(list.len()).unwrap_or(i32::MAX);
            let rows: Vec<NetRow> = list[list.len().saturating_sub(SHOWN)..]
                .iter()
                .map(row)
                .collect();
            let on = store::is_on(&home);
            on_ui(&weak, move |ui| {
                ui.set_rows(ModelRc::new(VecModel::from(rows)));
                ui.set_total(total);
                ui.set_recording(on);
            });
        }
    });
}

#[allow(clippy::cast_possible_truncation)]
fn row(e: &Value) -> NetRow {
    let s = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let n = |k: &str| e.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let status = report::status(e);
    NetRow {
        id: i32::try_from(store::id_of(e)).unwrap_or(i32::MAX),
        method: s("method").into(),
        bad: status == "ERR" || status.starts_with('4') || status.starts_with('5'),
        status: status.into(),
        kind: s("type").into(),
        size: report::size(n("size")).into(),
        ms: format!("{:.0} ms", n("ms")).into(),
        url: s("url").into(),
    }
}

/// The user's Downloads folder, else the capture folder.
fn export_dir(home: &Path) -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(|h| PathBuf::from(h).join("Downloads"))
        .filter(|d| d.is_dir())
        .unwrap_or_else(|| store::dir(home))
}

fn stamp() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(windows)]
fn copy(text: &str) -> bool {
    clipboard_win::set_clipboard_string(text).is_ok()
}

#[cfg(not(windows))]
fn copy(_text: &str) -> bool {
    false
}
