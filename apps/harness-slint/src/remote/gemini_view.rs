//! Gemini Web card on the Remote page: the user's Gemini app (gemini.google.com, Developer Mode) works in one
//! project through `https://<tunnel host>/mcp` (`harness_remote` `gemini`). Rust owns the state; the server thread
//! stores [`GeminiStatus`] here and the page timer paints it.

use std::sync::Mutex;

use harness_remote::{ChatFocus, GeminiStatus, RemoteHandle};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{send, Cmd};
use crate::ui::{AppWindow, GeminiApproval, GeminiCallRow, RemoteUi};

static STATUS: Mutex<Option<GeminiStatus>> = Mutex::new(None);
/// The chat open in Harness; kept here so a server started later still gets it.
static FOCUS: Mutex<Option<ChatFocus>> = Mutex::new(None);

thread_local! {
    static PAINTED: std::cell::RefCell<Option<GeminiStatus>> = const { std::cell::RefCell::new(None) };
}

fn slot() -> std::sync::MutexGuard<'static, Option<GeminiStatus>> {
    STATUS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn focus() -> Option<ChatFocus> {
    FOCUS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Core thread: the chat now shows `session`; the web AI apps follow it (its folder, `read_session`).
pub fn chat_opened(session: &str, title: &str, workspace: &str) {
    let next = (!workspace.trim().is_empty()).then(|| ChatFocus {
        session: session.to_owned(),
        title: title.to_owned(),
        workspace: std::path::PathBuf::from(workspace.trim()),
    });
    let mut slot = FOCUS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if *slot == next {
        return;
    }
    *slot = next;
    drop(slot);
    send(Cmd::GeminiFocus);
}

/// Server thread: publish the running server's status.
pub(super) fn store(handle: &RemoteHandle) {
    *slot() = Some(handle.gemini_status());
}

/// Server thread: the server stopped.
pub(super) fn clear() {
    *slot() = None;
}

/// Server thread: keep the card in step with a running server (`start_server` sends the settings).
pub(super) fn attach(runtime: &tokio::runtime::Runtime, handle: &RemoteHandle) {
    store(handle);
    let watched = handle.clone();
    runtime.spawn(async move {
        let mut changes = watched.gemini_changes();
        loop {
            store(&watched);
            if changes.changed().await.is_err() {
                break;
            }
        }
    });
}

/// `remote.geminiWeb` / `remote.geminiProject` as stored.
fn settings() -> (bool, String) {
    crate::settings::current().map_or((false, String::new()), |s| {
        (s.remote.gemini_web, s.remote.gemini_project.clone())
    })
}

/// Server thread: switches Gemini Web on/off and sets its project.
pub(super) fn configure(handle: &RemoteHandle, on: bool, project: &str) {
    let project = (!project.trim().is_empty()).then(|| std::path::PathBuf::from(project.trim()));
    handle.set_gemini(on, project);
    handle.set_gemini_focus(focus());
    store(handle);
}

/// Server thread: one of the card's commands on the running server.
pub(super) fn apply(handle: &RemoteHandle, cmd: Cmd) {
    match cmd {
        Cmd::Gemini { on, project } => configure(handle, on, &project),
        Cmd::GeminiDecide(id, allow) => handle.gemini_decide(&id, allow),
        Cmd::GeminiRevoke => {
            if let Err(error) = handle.gemini_revoke_all() {
                super::snapshot().note = super::not_saved("The web AI apps", &error);
            }
        }
        Cmd::GeminiMode(mode) => {
            handle.set_gemini_mode(&mode);
            store(handle);
        }
        Cmd::GeminiFocus => {
            handle.set_gemini_focus(focus());
            store(handle);
        }
        _ => {}
    }
}

fn sv(text: &str) -> SharedString {
    SharedString::from(text)
}

fn ago(at_ms: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default();
    let secs = now.saturating_sub(at_ms) / 1000;
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        _ => format!("{} h ago", secs / 3600),
    }
}

/// UI timer: paints the card when the status changed.
pub(super) fn paint(ui: &RemoteUi<'_>) {
    let status = slot().clone();
    let changed = PAINTED.with(|p| {
        let mut p = p.borrow_mut();
        let changed = *p != status;
        p.clone_from(&status);
        changed
    });
    let on = crate::settings::current().is_some_and(|s| s.remote.gemini_web);
    // 项目跟随 Harness 当前打开的聊天；服务器没开时退回到卡片上选的文件夹。
    let project = status
        .as_ref()
        .and_then(|s| s.project.clone())
        .unwrap_or_else(|| {
            focus().map_or_else(
                || {
                    crate::settings::current()
                        .map(|s| s.remote.gemini_project.clone())
                        .unwrap_or_default()
                },
                |f| f.workspace.to_string_lossy().into_owned(),
            )
        });
    let chat = status
        .as_ref()
        .map_or_else(|| focus().map(|f| f.title), |s| s.chat.clone())
        .unwrap_or_default();
    ui.set_gemini_on(on);
    ui.set_gemini_project(sv(&project));
    ui.set_gemini_chat(sv(&chat));
    let mode = crate::settings::current().map_or_else(
        || "acceptEdits".to_owned(),
        |s| s.remote.gemini_mode.clone(),
    );
    ui.set_gemini_mode(sv(&mode));
    if !changed {
        return;
    }
    let status = status.unwrap_or_default();
    ui.set_gemini_url(sv(status.mcp_url.as_deref().unwrap_or("")));
    ui.set_gemini_code(sv(status.sign_in_code.as_deref().unwrap_or("")));
    ui.set_gemini_app(sv(status.sign_in_app.as_deref().unwrap_or("An AI app")));
    ui.set_gemini_connected(i32::try_from(status.connected).unwrap_or(i32::MAX));
    ui.set_gemini_locked(status.locked);
    let approvals: Vec<GeminiApproval> = status
        .approvals
        .iter()
        .map(|a| GeminiApproval {
            id: sv(&a.id),
            command: sv(&a.command),
            reason: sv(&a.reason),
            approved: a.approved,
        })
        .collect();
    ui.set_gemini_approvals(ModelRc::new(VecModel::from(approvals)));
    let calls: Vec<GeminiCallRow> = status
        .activity
        .iter()
        .take(8)
        .map(|c| GeminiCallRow {
            title: sv(&c.title),
            when: sv(&ago(c.at_ms)),
            ok: c.ok,
        })
        .collect();
    ui.set_gemini_calls(ModelRc::new(VecModel::from(calls)));
}

/// Page callbacks of the card.
pub(super) fn wire(window: &AppWindow) {
    let ui = window.global::<RemoteUi>();
    ui.on_gemini_toggle(|on| {
        crate::settings::patch_setting("remote.geminiWeb", serde_json::Value::from(on));
        // 设置写入是异步的：直接把新值带给服务器线程，不要再读一次旧快照。
        send(Cmd::Gemini {
            on,
            project: settings().1,
        });
    });
    ui.on_gemini_pick_project(|| {
        let (on, start) = settings();
        let mut dialog = rfd::FileDialog::new().set_title("Project folder for Gemini");
        if !start.is_empty() {
            dialog = dialog.set_directory(&start);
        }
        if let Some(dir) = dialog.pick_folder() {
            let project = dir.to_string_lossy().into_owned();
            crate::settings::patch_setting(
                "remote.geminiProject",
                serde_json::Value::from(project.clone()),
            );
            send(Cmd::Gemini { on, project });
        }
    });
    ui.on_gemini_set_mode(|mode| {
        crate::settings::patch_setting("remote.geminiMode", serde_json::Value::from(mode.as_str()));
        send(Cmd::GeminiMode(mode.to_string()));
    });
    ui.on_gemini_decide(|id, allow| send(Cmd::GeminiDecide(id.to_string(), allow)));
    ui.on_gemini_disconnect(|| send(Cmd::GeminiRevoke));
}
