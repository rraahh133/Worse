//! The dialog that makes or changes a personal agent. Its fields live in `MembersUi`; they are read once, on Save.

use std::path::PathBuf;

use harness_core_api::{personal_member, PersonalAgent};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{ask, open_chat, refresh, BOOK};
use crate::bridge::{orchestra_agents, with_state, workspace_path};
use crate::core::MembersCall;
use crate::ui::{AgentsUi, AppWindow, MembersUi, SelectOption};

/// Opens the dialog: empty for a new agent, else with what `id` has.
pub(super) fn edit(window: &AppWindow, id: &str) {
    let agents = orchestra_agents();
    let found = BOOK.with(|b| {
        let b = b.borrow();
        b.roster
            .members
            .personal
            .iter()
            .find(|a| a.id == id)
            .cloned()
    });
    let draft = found.unwrap_or_else(|| {
        let usable = |id: &str| agents.iter().any(|a| a.0 == id && a.2);
        let mut sticky = String::new();
        with_state(|s| sticky.clone_from(&s.sticky));
        let agent = if usable(&sticky) {
            sticky
        } else {
            agents
                .iter()
                .find(|a| a.2)
                .map(|a| a.0.clone())
                .unwrap_or_default()
        };
        PersonalAgent {
            agent: agent.as_str().into(),
            ..PersonalAgent::default()
        }
    });
    let ui = window.global::<MembersUi>();
    let options = agents.iter().filter(|a| a.2).map(|a| SelectOption {
        id: a.0.as_str().into(),
        label: a.1.as_str().into(),
    });
    ui.set_agents(ModelRc::new(options.collect::<VecModel<_>>()));
    ui.set_draft_id(draft.id.as_str().into());
    ui.set_draft_name(draft.name.as_str().into());
    ui.set_draft_avatar(draft.avatar.as_str().into());
    ui.set_draft_agent(draft.agent.as_str().into());
    ui.set_draft_model(draft.model.as_str().into());
    ui.set_draft_instructions(draft.instructions.as_str().into());
    ui.set_draft_folder(draft.workspace_path.as_str().into());
    ui.set_error("".into());
    ui.set_saving(false);
    models_changed(window);
    ui.set_dialog_open(true);
    if window.global::<AgentsUi>().get_cards().row_count() == 0 {
        // The models come with the agent cards, which Settings reads when it opens.
        window.global::<AgentsUi>().invoke_refresh();
    }
}

/// Names of the drafted agent and model, and the models it offers.
pub(crate) fn models_changed(window: &AppWindow) {
    let ui = window.global::<MembersUi>();
    let agent = ui.get_draft_agent();
    let model = ui.get_draft_model();
    let name = orchestra_agents()
        .into_iter()
        .find(|a| a.0 == agent.as_str())
        .map_or_else(|| agent.to_string(), |a| a.1);
    ui.set_draft_agent_name(name.into());
    let (models, label) = crate::orchestra::card_models(window, &agent, &model);
    ui.set_models(models);
    ui.set_draft_model_label(label.into());
}

pub(super) fn save(window: &AppWindow) {
    let ui = window.global::<MembersUi>();
    if ui.get_saving() {
        return;
    }
    let id = ui.get_draft_id();
    let agent = PersonalAgent {
        id: id.to_string(),
        name: ui.get_draft_name().trim().to_owned(),
        avatar: ui.get_draft_avatar().to_string(),
        agent: ui.get_draft_agent().as_str().into(),
        model: ui.get_draft_model().to_string(),
        instructions: ui.get_draft_instructions().trim().to_owned(),
        workspace_path: ui.get_draft_folder().to_string(),
    };
    ui.set_error("".into());
    ui.set_saving(true);
    let weak = window.as_weak();
    ask(
        |reply| MembersCall::Save(agent, reply),
        move |answer| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let ui = window.global::<MembersUi>();
            ui.set_saving(false);
            match answer {
                Ok(saved) => {
                    ui.set_dialog_open(false);
                    refresh();
                    if id.is_empty() {
                        open_chat(personal_member(&saved.id), false);
                    }
                }
                Err(error) => ui.set_error(error.to_string().into()),
            }
        },
    );
}

/// The folder dialog blocks, so it runs on its own thread.
pub(super) fn choose_folder(window: &AppWindow) {
    let start = PathBuf::from(window.global::<MembersUi>().get_draft_folder().as_str());
    let start = if start.is_dir() {
        start
    } else {
        PathBuf::from(workspace_path())
    };
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let mut dialog = rfd::FileDialog::new();
        if start.is_dir() {
            dialog = dialog.set_directory(&start);
        }
        let Some(dir) = dialog.pick_folder() else {
            return;
        };
        let _ = weak.upgrade_in_event_loop(move |window| {
            window
                .global::<MembersUi>()
                .set_draft_folder(dir.to_string_lossy().as_ref().into());
        });
    });
}
