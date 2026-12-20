//! Sign-in of store agents (Agent Store rows and the detail page card): asks the hub for the agent's sign-in
//! methods and status, and runs one.

use harness_core_api as api;
use slint::{ComponentHandle, SharedString};

use super::super::{model, with_state};
use super::start;
use crate::ui::{SignInMethod, StoreUi};

pub(super) fn wire(ui: &StoreUi<'_>) {
    ui.on_sign_in(|id, method| {
        with_state(|s| {
            let ui = s.window.global::<StoreUi>();
            ui.set_sign_in_id(id.clone());
            ui.set_sign_in_message(SharedString::new());
            ui.set_sign_in_status(SharedString::new());
            ui.set_sign_in_methods(model(Vec::new()));
        });
        let method = (!method.is_empty()).then(|| method.to_string());
        let line = if method.is_some() {
            "Signing in…"
        } else {
            "Asking the agent…"
        };
        start(
            &id,
            api::AgentStoreOp::SignIn {
                id: id.to_string(),
                method,
            },
            line,
        );
    });
}

/// Opens `OpenCode`'s `auth login` console for `OpenCode` account `id`, writing that account's own profile.
pub(in crate::settings) fn open_opencode_login(id: &str) {
    start(
        id,
        api::AgentStoreOp::SignIn {
            id: id.to_owned(),
            method: Some("harness-opencode-add".into()),
        },
        "Signing in…",
    );
}

pub(super) fn show(ui: &StoreUi<'_>, state: &api::SignInState) {
    ui.set_sign_in_id(state.id.clone().into());
    ui.set_sign_in_message(state.message.clone().unwrap_or_default().into());
    ui.set_sign_in_status(state.status.clone().unwrap_or_default().into());
    ui.set_sign_in_methods(model(
        state
            .methods
            .iter()
            .map(|m| SignInMethod {
                id: m.id.clone().into(),
                name: m.name.clone().into(),
                description: m.description.clone().unwrap_or_default().into(),
                terminal: m.terminal,
            })
            .collect(),
    ));
}
