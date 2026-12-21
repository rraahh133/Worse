//! Orchestra › Machine mode › Computer executor: the models of every usable agent (Claude Code, Codex and
//! API providers) as one list of `agent::model` choices for `computer_task`.

use slint::{ComponentHandle, Model, SharedString};

use crate::ui::{AgentsUi, AppWindow, OrchestraUi, SelectOption};

use super::{sv, sync};

fn options(w: &AppWindow) -> Vec<SelectOption> {
    let cards = w.global::<AgentsUi>().get_cards();
    let mut out = Vec::new();
    for card in (0..cards.row_count()).filter_map(|i| cards.row_data(i)) {
        if !card.installed || !card.enabled || card.adapter_missing {
            continue;
        }
        let models: Vec<SelectOption> = (0..card.models.row_count())
            .filter_map(|i| card.models.row_data(i))
            .filter(|m| !m.id.trim().is_empty())
            .collect();
        if models.is_empty() {
            out.push(SelectOption {
                id: sv(&format!("{}::", card.id)),
                label: sv(&format!("{} · default model", card.name)),
            });
        }
        for m in models {
            out.push(SelectOption {
                id: sv(&format!("{}::{}", card.id, m.id)),
                label: sv(&format!("{} · {}", card.name, m.label)),
            });
        }
    }
    out
}

/// Publishes the choices to the Orchestra page.
pub(super) fn publish(w: &AppWindow) {
    let ui = w.global::<OrchestraUi>();
    sync(&ui.get_executor_options(), options(w), |m| {
        ui.set_executor_options(m);
    });
}

/// Label of the stored `agent::model` choice ("" = the default executor, shown by the placeholder).
pub(super) fn label(w: &AppWindow, id: &str) -> SharedString {
    if id.trim().is_empty() {
        return SharedString::new();
    }
    let list = w.global::<OrchestraUi>().get_executor_options();
    (0..list.row_count())
        .filter_map(|i| list.row_data(i))
        .find(|o| o.id.as_str() == id)
        .map_or_else(|| sv(&id.replace("::", " · ")), |o| o.label)
}
