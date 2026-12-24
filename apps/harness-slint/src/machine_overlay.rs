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

use crate::ui::{AppWindow, MachineOverlay, ScreenUi};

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
    /// Sessions whose turn runs now (`Event::Running`), by session id, with the time it started.
    running: std::collections::BTreeMap<String, SystemTime>,
    /// When a session's last turn ended, by its `machine-live` directory name.
    ended: std::collections::BTreeMap<String, SystemTime>,
    /// Session whose log is newest (Stop cancels it).
    session: String,
    /// Off unless turned on with the Live tab's overlay button (`<home>/overlay-on` exists).
    off: bool,
    /// When Stop was pressed: the pill stays away until a newer action.
    stopped: Option<SystemTime>,
    /// The open chat and the agent now at its controls (id, name), from the dock (`machine_view.rs`).
    open: (String, String, String),
}

/// The open chat or its agent changed (the dock's options, `machine_view::set_session`).
pub(crate) fn set_open(session: &str, agent: &str, agent_name: &str) {
    WATCH.with(|cell| {
        cell.borrow_mut().open = (session.to_owned(), agent.to_owned(), agent_name.to_owned());
    });
}

thread_local! {
    static OVERLAY: RefCell<Option<MachineOverlay>> = const { RefCell::new(None) };
    static WATCH: RefCell<Watch> = RefCell::default();
    /// The Win32 setup of the pill (position, no focus, out of captures) took effect.
    static PREPARED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starts watching the action logs of every session.
pub(crate) fn install(app: &AppWindow, home: &Path) {
    // 修复：胶囊以前默认开启，用户没有打开它也会一直浮在所有窗口上面；现在默认关闭，由用户在 Live 里打开。
    let marker = home.join("overlay-on");
    let off = !marker.exists();
    let screen = app.global::<ScreenUi>();
    screen.set_overlay(!off);
    let weak = app.as_weak();
    screen.on_open_composer(move || {
        // 修复：再点一次按钮应当关闭输入框，以前只会重新打开。
        if compose::active() {
            compose::close();
        } else if let Some(app) = weak.upgrade() {
            compose::open(&app);
        }
    });
    screen.on_set_overlay(move |on| {
        let saved = if on {
            std::fs::write(&marker, b"")
        } else {
            std::fs::remove_file(&marker).or_else(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(e)
                }
            })
        };
        if let Err(error) = saved {
            eprintln!("harness-slint: saving the overlay switch failed: {error}");
        }
        WATCH.with(|cell| cell.borrow_mut().off = !on);
        if !on {
            OVERLAY.with(|cell| {
                if let Some(overlay) = cell.borrow().as_ref() {
                    native::set_visible(overlay.window(), false);
                }
            });
            compose::close();
        }
    });
    let weak = app.as_weak();
    WATCH.with(|cell| {
        let mut w = cell.borrow_mut();
        w.off = off;
        w.root = home.join("machine-live");
        w.timer.start(TimerMode::Repeated, POLL, move || {
            if let Some(app) = weak.upgrade() {
                poll(&app);
            }
        });
    });
}

/// A session's turn started or ended (every session, from `bridge/events.rs`).
pub(crate) fn set_running(session: &str, running: bool) {
    WATCH.with(|cell| {
        let mut w = cell.borrow_mut();
        if running {
            // A new turn: an earlier Stop no longer applies.
            w.stopped = None;
            w.running
                .entry(session.to_owned())
                .or_insert_with(SystemTime::now);
        } else if w.running.remove(session).is_some() {
            let dir = harness_agent_hub::machine::gate_name(session);
            w.ended.insert(dir, SystemTime::now());
        }
    });
}

/// Sessions that controlled the computer in the turn they run now, by `machine-live` directory → session id.
fn machine_turns() -> Vec<(String, String)> {
    WATCH.with(|cell| {
        let w = cell.borrow();
        w.running
            .iter()
            .map(|(id, started)| (harness_agent_hub::machine::gate_name(id), id, started))
            // 修复：以前只要会话是 Machine 模式，回合一开始就显示“正在思考”，即使根本没有操作电脑；
            // 现在要本回合里真的有过电脑操作才显示，之后一直保留到回合结束。
            .filter(|(dir, _, started)| acted_since(&w.root.join(dir), **started))
            .map(|(dir, id, _)| (dir, id.clone()))
            .collect()
    })
}

fn acted_since(dir: &Path, started: SystemTime) -> bool {
    std::fs::metadata(dir.join("events.jsonl"))
        .and_then(|m| m.modified())
        .is_ok_and(|at| at >= started)
}

fn poll(app: &AppWindow) {
    OVERLAY.with(|cell| {
        if let Some(overlay) = cell.borrow().as_ref() {
            native::fit(overlay.window());
        }
    });
    // The text field is open: the pill belongs to it until it is sent or closed (also with the status pill off).
    if compose::active() {
        compose::tick();
        return;
    }
    let (root, off) = WATCH.with(|cell| {
        let w = cell.borrow();
        (w.root.clone(), w.off)
    });
    if off {
        update(app, None);
        return;
    }
    // 修复：以前只看最后一次动作，模型思考超过 20 秒胶囊就消失；操作过电脑的回合还在跑时一直显示。
    let turns = machine_turns();
    let found = newest(&root);
    let (dir, path, modified) = match found {
        Some(found) if turns.is_empty() || turns.iter().any(|(dir, _)| *dir == found.0) => found,
        _ => {
            let Some((dir, _)) = turns.first() else {
                update(app, None);
                return;
            };
            (
                dir.clone(),
                root.join(dir).join("events.jsonl"),
                SystemTime::UNIX_EPOCH,
            )
        }
    };
    let running = turns
        .iter()
        .find(|(d, _)| *d == dir)
        .map(|(_, id)| id.clone());
    let age = SystemTime::now()
        .duration_since(modified)
        .unwrap_or(Duration::ZERO);
    // 修复：回合已经结束，胶囊还会停留 20 秒并显示“正在思考”；现在回合结束就隐藏。LINGER 只留给收不到
    // 回合事件的会话（computer_task 执行者）。
    let (stopped, ended) = WATCH.with(|cell| {
        let mut w = cell.borrow_mut();
        w.session = running.clone().unwrap_or_else(|| dir.clone());
        (
            w.stopped.is_some_and(|t| t >= modified),
            w.ended.get(&dir).is_some_and(|t| *t >= modified),
        )
    });
    if (running.is_none() && (ended || age > LINGER)) || stopped {
        update(app, None);
        return;
    }
    let event = last_event(&path).unwrap_or(Value::Null);
    let field = |key: &str| event.get(key).and_then(Value::as_str).unwrap_or_default();
    let busy = age < BUSY;
    let action = if busy {
        view::describe(field("kind"), field("text"))
    } else {
        String::new()
    };
    // 修复：日志里最后一条动作可能是上一个 agent（例如 Sumopod）留下的，换成 Claude 后它还没动手时
    // 胶囊仍显示 Sumopod；正在运行的会话就是打开的聊天时，用它当前的 agent。
    let open = WATCH.with(|cell| cell.borrow().open.clone());
    let current = running.as_deref() == Some(open.0.as_str()) && !open.1.is_empty();
    let (agent, name) = if current {
        (open.1.as_str(), open.2.as_str())
    } else {
        (field("agent_id"), field("agent"))
    };
    let name = if name.is_empty() { "Agent" } else { name };
    update(
        app,
        Some(View {
            agent,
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

/// Creates the pill window on first use (true when it was created now).
fn ensure(app: &AppWindow) -> Result<bool, String> {
    OVERLAY.with(|cell| {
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
        overlay.on_submit(|text| compose::submit(&text));
        overlay.on_dismiss(compose::close);
        *slot = Some(overlay);
        Ok(true)
    })
}

/// Shows the pill with `view`, or hides it (`None`).
fn update(app: &AppWindow, view: Option<View<'_>>) {
    // 修复：以前 Harness 自己在前台时隐藏胶囊，用户在 Harness 里发完提示后胶囊就不见了；现在始终显示。
    let Some(view) = view else {
        OVERLAY.with(|cell| {
            if let Some(overlay) = cell.borrow().as_ref() {
                native::set_visible(overlay.window(), false);
            }
        });
        return;
    };
    let created = match ensure(app) {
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
        } else {
            native::set_visible(overlay.window(), true);
        }
        // 修复：winit 的原生窗口在 show() 之后才真正创建，第一次设置时拿不到 HWND，
        // 导致胶囊停在左上角且会被截图拍到；现在每次轮询都重试，直到设置成功。
        if !PREPARED.get() {
            PREPARED.set(native::prepare(overlay.window()));
        }
    });
}

/// Brings Harness to the front (the pill was clicked, or Harness was started again).
pub(crate) fn raise(app: &AppWindow) {
    use slint::winit_030::WinitWindowAccessor;
    let _ = app.show();
    app.window().with_winit_window(|w| {
        w.set_minimized(false);
        w.focus_window();
    });
}

mod compose;
mod native;
mod view;

use view::View;

#[cfg(test)]
mod tests {
    use super::view::describe;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_turn_counts_only_after_it_used_the_computer() {
        let dir = std::env::temp_dir().join(format!("harness-overlay-{}", uuid::Uuid::new_v4()));
        let hour = std::time::Duration::from_secs(3600);
        let now = std::time::SystemTime::now();
        assert!(!super::acted_since(&dir, now - hour));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("events.jsonl"), "{}\n").unwrap();
        assert!(super::acted_since(&dir, now - hour));
        // The log is from an earlier turn.
        assert!(!super::acted_since(&dir, now + hour));
        std::fs::remove_dir_all(dir).unwrap();
    }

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
