//! "Antigravity accounts" group of the Agents page. The hub owns the account list and each account's own agy
//! profile (sign-in runs agy's Google login in the browser); this module mirrors the list into `AgentsUi`.

use std::cell::RefCell;

use harness_core_api as api;
use slint::{ComponentHandle, SharedString};

use super::{model, with_state};
use crate::ui::{AgentsUi, AgyAccountRow, AppWindow};

thread_local! {
    static ORDER: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn send(op: api::AgyAccountOp) {
    crate::bridge::send(crate::core::Command::AgyAccounts(op));
}

pub(super) fn refresh() {
    send(api::AgyAccountOp::List);
}

/// Account list (or the error of the last call) from the hub.
pub fn accounts(_sign_in: Option<&str>, result: Result<api::AgyAccounts, String>) {
    with_state(|s| {
        let ui = s.window.global::<AgentsUi>();
        match result {
            Ok(list) => {
                ui.set_agy_error(SharedString::new());
                ui.set_agy_available(list.available);
                ui.set_agy_live_signed_in(list.live_signed_in);
                ui.set_agy_pending(list.pending.clone().unwrap_or_default().into());
                let rows: Vec<AgyAccountRow> = list
                    .order
                    .iter()
                    .filter_map(|id| list.accounts.iter().find(|a| &a.id == id))
                    .map(|a| AgyAccountRow {
                        id: a.id.clone().into(),
                        name: a.name.clone().into(),
                        signed_in: a.signed_in,
                        active: a.active,
                        exhausted: a.exhausted,
                        enabled: s
                            .settings
                            .agent(&super::agents::agy_agent_id(&a.id))
                            .enabled,
                    })
                    .collect();
                ORDER.with(|o| *o.borrow_mut() = list.order);
                ui.set_agy_accounts(model(rows));
            }
            Err(error) => {
                ui.set_agy_pending(SharedString::new());
                ui.set_agy_error(error.into());
            }
        }
    });
}

fn move_up(id: &str) {
    let order = ORDER.with(|o| {
        let mut order = o.borrow().clone();
        if let Some(i) = order.iter().position(|x| x == id).filter(|i| *i > 0) {
            order.swap(i, i - 1);
        }
        order
    });
    send(api::AgyAccountOp::SetOrder { order });
}

pub(super) fn wire(window: &AppWindow) {
    let ui = window.global::<AgentsUi>();
    ui.on_agy_add(|name| {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        with_state(|s| {
            s.window
                .global::<AgentsUi>()
                .set_agy_label(SharedString::new());
        });
        send(api::AgyAccountOp::Add { name });
    });
    ui.on_agy_remove(|id| send(api::AgyAccountOp::Remove { id: id.into() }));
    ui.on_agy_sign_in(|id| {
        with_state(|s| {
            // 浏览器登录最长 5 分钟：先标记为登录中，hub 返回列表时 pending 会被清空。
            let ui = s.window.global::<AgentsUi>();
            ui.set_agy_error(SharedString::new());
            ui.set_agy_pending(id.clone());
        });
        send(api::AgyAccountOp::SignIn { id: id.into() });
    });
    ui.on_agy_use(|id| send(api::AgyAccountOp::Use { id: id.into() }));
    ui.on_agy_import(|| {
        send(api::AgyAccountOp::Import {
            name: "Main".into(),
        });
    });
    ui.on_agy_done(|| send(api::AgyAccountOp::FinishSignIn));
    ui.on_agy_refresh(refresh);
    ui.on_agy_move_up(|id| move_up(&id));
}
