use std::time::Duration;

use harness_core_api::Orchestra;
use slint::ComponentHandle;

use crate::ui::{AgentsUi, OrchestraUi, SettingsUi};

use super::{edit, render, save_now, sv, window, STATE};

#[allow(clippy::too_many_lines)]
pub(super) fn install_v3_callbacks(ui: &OrchestraUi<'_>) {
    ui.on_open_diagram(|| {
        edit(false, |s| {
            "diagram".clone_into(&mut s.view);
            s.confirm_clear = false;
        });
    });
    ui.on_close_diagram(|| {
        edit(false, |s| {
            s.view.clear();
            s.confirm_clear = false;
        });
    });
    ui.on_open_add_helper(|parent| {
        let agents = crate::bridge::orchestra_agents();
        edit(false, |s| {
            s.sheet
                .open_add(&s.graph, &agents, parent.as_str(), "", "", 1);
            s.confirm_clear = false;
        });
    });
    ui.on_open_add_example(|instructions, agent_hint, role| {
        let agents = crate::bridge::orchestra_agents();
        edit(false, |s| {
            s.sheet.open_add(
                &s.graph,
                &agents,
                "",
                instructions.as_str(),
                agent_hint.as_str(),
                role,
            );
        });
    });
    ui.on_open_edit_helper(|node_idx| {
        edit(false, |s| {
            s.sheet.open_edit(&s.graph, node_idx);
            s.confirm_clear = false;
        });
    });
    ui.on_open_change_leader(|| {
        let agents = crate::bridge::orchestra_agents();
        edit(false, |s| s.sheet.open_leader(&s.graph, &agents, false));
    });
    ui.on_open_add_leader(|| {
        let agents = crate::bridge::orchestra_agents();
        edit(false, |s| s.sheet.open_leader(&s.graph, &agents, true));
    });
    ui.on_sheet_pick_agent(|id| {
        edit(false, |s| {
            if s.sheet.agent != id.as_str() {
                s.sheet.model.clear();
            }
            s.sheet.agent = id.to_string();
        });
    });
    ui.on_sheet_set_model(|id| {
        edit(false, |s| s.sheet.model = id.to_string());
    });
    ui.on_sheet_set_role(|role| {
        edit(false, |s| s.sheet.role = role);
    });
    ui.on_sheet_set_instructions(|text| {
        // Keep STATE synced without pushing back into the TextArea while typing.
        STATE.with(|cell| cell.borrow_mut().sheet.instructions = text.to_string());
    });
    ui.on_sheet_save(|| {
        let agents = crate::bridge::orchestra_agents();
        let saved = STATE.with(|cell| {
            let mut guard = cell.borrow_mut();
            let s = &mut *guard;
            s.sheet.apply_save(&mut s.graph, &agents, &mut s.selected)
        });
        render();
        if saved {
            save_now();
        }
    });
    ui.on_sheet_remove(|| {
        let removed = STATE.with(|cell| {
            let mut guard = cell.borrow_mut();
            let s = &mut *guard;
            s.sheet.apply_remove(&mut s.graph, &mut s.selected)
        });
        render();
        if removed {
            save_now();
        }
    });
    ui.on_sheet_close(|| edit(false, |s| s.sheet.close()));
    ui.on_open_agent_in_settings(|agent_id| {
        let id = agent_id.to_string();
        edit(false, |s| s.sheet.close());
        // Defer cross-page navigation to the next event-loop turn so no RefCell borrow is held.
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(w) = window() {
                w.global::<SettingsUi>().invoke_open_page(sv("agents"));
                w.global::<AgentsUi>().invoke_open_agent_detail(sv(&id));
            }
        });
    });
    ui.on_disconnect_selected(|| {
        edit(true, |s| {
            let sel = s.selected.clone();
            if !sel.is_empty() {
                s.graph.edges.retain(|e| e.from != sel && e.to != sel);
            }
        });
    });
    ui.on_request_clear(|| {
        let should_clear = STATE.with(|cell| {
            let mut s = cell.borrow_mut();
            if s.confirm_clear {
                s.graph = Orchestra::default();
                s.selected.clear();
                s.confirm_clear = false;
                true
            } else {
                s.confirm_clear = true;
                false
            }
        });
        render();
        if should_clear {
            save_now();
        }
    });
    ui.on_escape(|| {
        edit(false, |s| {
            if s.sheet.open {
                s.sheet.close();
            } else if !s.view.is_empty() {
                s.view.clear();
                s.confirm_clear = false;
            }
        });
    });
}
