//! Computer use overlay: a pill at the top of the primary screen, above every window, while any agent controls
//! the computer (`ui/machine_overlay.slint`): the chat itself or a `computer_task` executor. It shows who is at
//! the controls and the last action; Stop cancels that session's turn.
//!
//! The `harness-computer` helper appends every action to `<home>/machine-live/<session>/events.jsonl`
//! (`computer_mcp.rs`); a timer here looks at the newest of those logs.
//!
//! On Windows the pill never takes focus (`WS_EX_NOACTIVATE`), has no taskbar button, and is left out of
//! screen captures (`WDA_EXCLUDEFROMCAPTURE`), so the agent's screenshots never show it. When the agent
//! points at it, the helper hides it (`computer_mcp/focus.rs`); it comes back once the pointer left it.

use std::cell::RefCell;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::ui::{AppWindow, MachineOverlay};

/// Title of the overlay window (the winit attributes hook and the helper recognise it by this).
pub(crate) const TITLE: &str = "Harness overlay";
/// How often the action logs are checked.
const POLL: Duration = Duration::from_millis(250);
/// An action this recent means the agent is acting right now.
const BUSY: Duration = Duration::from_secs(5);
/// The pill stays up this long after the last action (the agent thinks between actions).
const LINGER: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Watch {
    root: PathBuf,
    timer: Timer,
    /// Session whose log is newest (Stop cancels it).
    session: String,
    /// When Stop was pressed: the pill stays away until a newer action.
    stopped: Option<SystemTime>,
}

thread_local! {
    static OVERLAY: RefCell<Option<MachineOverlay>> = const { RefCell::new(None) };
    static WATCH: RefCell<Watch> = RefCell::default();
}

/// Starts watching the action logs of every session.
pub(crate) fn install(app: &AppWindow, home: &Path) {
    let weak = app.as_weak();
    WATCH.with(|cell| {
        let mut w = cell.borrow_mut();
        w.root = home.join("machine-live");
        w.timer.start(TimerMode::Repeated, POLL, move || {
            if let Some(app) = weak.upgrade() {
                poll(&app);
            }
        });
    });
}

fn poll(app: &AppWindow) {
    let root = WATCH.with(|cell| cell.borrow().root.clone());
    let Some((session, path, modified)) = newest(&root) else {
        update(app, None);
        return;
    };
    let age = SystemTime::now()
        .duration_since(modified)
        .unwrap_or(Duration::ZERO);
    let stopped = WATCH.with(|cell| {
        let mut w = cell.borrow_mut();
        w.session.clone_from(&session);
        w.stopped.is_some_and(|t| t >= modified)
    });
    if age > LINGER || stopped {
        update(app, None);
        return;
    }
    let event = last_event(&path).unwrap_or(Value::Null);
    let field = |key: &str| event.get(key).and_then(Value::as_str).unwrap_or_default();
    let busy = age < BUSY;
    let action = if busy {
        describe(field("kind"), field("text"))
    } else {
        String::new()
    };
    let name = match field("agent") {
        "" => "Agent",
        name => name,
    };
    update(
        app,
        Some(View {
            agent: field("agent_id"),
            agent_name: name,
            action: &action,
            busy,
        }),
    );
}

/// The session whose action log changed last: (session, log path, time).
fn newest(root: &Path) -> Option<(String, PathBuf, SystemTime)> {
    std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path().join("events.jsonl");
            let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
            Some((
                entry.file_name().to_string_lossy().into_owned(),
                path,
                modified,
            ))
        })
        .max_by_key(|(_, _, modified)| *modified)
}

/// The last complete line of the log (only its tail is read).
fn last_event(path: &Path) -> Option<Value> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(4096))).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    text.lines()
        .rev()
        .find_map(|line| serde_json::from_str(line.trim()).ok())
}

/// Stop: cancels the turn of the session at the controls; the pill goes away until its next action.
fn stop(app: &AppWindow) {
    let session = WATCH.with(|cell| {
        let mut w = cell.borrow_mut();
        w.stopped = Some(SystemTime::now());
        w.session.clone()
    });
    if !session.is_empty() {
        crate::bridge::send(crate::core::Command::Cancel { session });
    }
    update(app, None);
}

/// What the pill shows.
struct View<'a> {
    agent: &'a str,
    agent_name: &'a str,
    action: &'a str,
    busy: bool,
}

/// Shows the pill with `view`, or hides it (`None`).
fn update(app: &AppWindow, view: Option<View<'_>>) {
    // Harness itself in front: the Live tab already shows the same, the pill would only cover it.
    let view = view.filter(|_| !app_focused(app));
    let Some(view) = view else {
        OVERLAY.with(|cell| {
            if let Some(overlay) = cell.borrow().as_ref() {
                native::set_visible(overlay.window(), false);
            }
        });
        return;
    };
    let created = OVERLAY.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_some() {
            return Ok(false);
        }
        let overlay = MachineOverlay::new().map_err(|e| e.to_string())?;
        let weak = app.as_weak();
        overlay.on_stop(move || {
            if let Some(app) = weak.upgrade() {
                stop(&app);
            }
        });
        let weak = app.as_weak();
        overlay.on_show_app(move || {
            if let Some(app) = weak.upgrade() {
                raise(&app);
            }
        });
        *slot = Some(overlay);
        Ok::<bool, String>(true)
    });
    let created = match created {
        Ok(created) => created,
        Err(error) => {
            eprintln!("harness-slint: machine overlay unavailable: {error}");
            return;
        }
    };
    OVERLAY.with(|cell| {
        let slot = cell.borrow();
        let Some(overlay) = slot.as_ref() else {
            return;
        };
        overlay.set_agent(view.agent.into());
        overlay.set_agent_name(view.agent_name.into());
        overlay.set_action(view.action.into());
        overlay.set_busy(view.busy);
        if created {
            if let Err(error) = overlay.show() {
                eprintln!("harness-slint: machine overlay show failed: {error}");
                return;
            }
            native::prepare(overlay.window());
        } else {
            native::set_visible(overlay.window(), true);
        }
    });
}

/// The main window has keyboard focus.
fn app_focused(app: &AppWindow) -> bool {
    use slint::winit_030::WinitWindowAccessor;
    app.window()
        .with_winit_window(slint::winit_030::winit::window::Window::has_focus)
        .unwrap_or(false)
}

/// Brings Harness to the front (the pill was clicked).
fn raise(app: &AppWindow) {
    use slint::winit_030::WinitWindowAccessor;
    let _ = app.show();
    app.window().with_winit_window(|w| {
        w.set_minimized(false);
        w.focus_window();
    });
}

/// One line for the pill: what the action was, from an event of the log.
fn describe(kind: &str, text: &str) -> String {
    let verb = match kind {
        "click" => "Click",
        "double" => "Double-click",
        "right" => "Right-click",
        "move" => "Move",
        "drag" => "Drag",
        "drop" => "Drop",
        "scroll" => "Scroll",
        "type" => "Type",
        "key" => "Press",
        "screenshot" => "Look at the screen",
        "windows" => "List the windows",
        "open" => "Open",
        "elements" => "Read the controls",
        other => other,
    };
    let text = text.trim();
    if text.is_empty() {
        verb.to_owned()
    } else {
        let short: String = text.chars().take(70).collect();
        format!("{verb} {short}")
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod native {
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, SetWindowDisplayAffinity,
        SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE,
        SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WS_EX_APPWINDOW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    /// Gap between the top of the work area and the pill, in physical pixels.
    const TOP: i32 = 8;

    fn hwnd(window: &slint::Window) -> Option<HWND> {
        window
            .with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(raw) => Some(raw.hwnd.get() as HWND),
                _ => None,
            })
            .flatten()
    }

    fn rect(hwnd: HWND) -> Option<RECT> {
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: `hwnd` is the live overlay window; `r` is a valid out pointer.
        (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then_some(r)
    }

    /// No focus, no taskbar button, not in screenshots, top centre of the primary work area.
    #[allow(clippy::cast_possible_wrap)]
    pub(super) fn prepare(window: &slint::Window) {
        let Some(hwnd) = hwnd(window) else {
            return;
        };
        // SAFETY: plain Win32 calls on our own live window; out pointers are valid locals.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let ex =
                (ex | (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as isize) & !(WS_EX_APPWINDOW as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = u32::try_from(std::mem::size_of::<MONITORINFO>()).unwrap_or(0);
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return;
            }
            let Some(own) = rect(hwnd) else {
                return;
            };
            let work = info.rcWork;
            let width = own.right - own.left;
            let x = work.left + (work.right - work.left - width) / 2;
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                work.top + TOP,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Shows or hides the pill without activating it. A pill the helper hid (the agent pointed at it)
    /// comes back only once the pointer is off it.
    pub(super) fn set_visible(window: &slint::Window, visible: bool) {
        let Some(hwnd) = hwnd(window) else {
            return;
        };
        // SAFETY: plain Win32 calls on our own live window; out pointers are valid locals.
        unsafe {
            let shown = IsWindowVisible(hwnd) != 0;
            if shown == visible {
                return;
            }
            if !visible {
                ShowWindow(hwnd, SW_HIDE);
                return;
            }
            let mut cursor = POINT { x: 0, y: 0 };
            if let (true, Some(r)) = (GetCursorPos(&mut cursor) != 0, rect(hwnd)) {
                let over = cursor.x >= r.left
                    && cursor.x < r.right
                    && cursor.y >= r.top
                    && cursor.y < r.bottom;
                if over {
                    return;
                }
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

#[cfg(not(windows))]
mod native {
    pub(super) fn prepare(_window: &slint::Window) {}

    pub(super) fn set_visible(window: &slint::Window, visible: bool) {
        let _ = if visible {
            window.show()
        } else {
            window.hide()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::describe;

    #[test]
    fn describes_actions_in_one_line() {
        assert_eq!(
            describe("click", "left at 640, 360"),
            "Click left at 640, 360"
        );
        assert_eq!(describe("screenshot", ""), "Look at the screen");
        assert_eq!(describe("type", &"x".repeat(200)).chars().count(), 75);
    }
}
