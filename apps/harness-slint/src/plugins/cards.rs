//! Discover grid and category chips of Settings › Plugins v1 (FigCraft frame 7942), derived from the
//! `connectors` / `rows` / `categories` models `rows::push` just wrote; plus the connector detail sheet.

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::ui::{ConnectorRow, PluginCard, PluginCardPair, PluginRow, PluginsUi};

/// Category chips shown before "More (n)".
const HEAD: usize = 4;

fn title_case(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

fn connector_card(c: &ConnectorRow) -> PluginCard {
    let meta = if c.publisher.is_empty() {
        "Connector".to_owned()
    } else {
        format!("Connector · {}", c.publisher)
    };
    PluginCard {
        kind: "connector".into(),
        id: c.id.clone(),
        title: c.title.clone(),
        meta: meta.into(),
        description: c.description.clone(),
        category: title_case(&c.category).into(),
        icon: c.icon.clone(),
        has_icon: c.has_icon,
        verified: c.verified,
        busy: c.busy,
        installable: true,
        public: c.public,
        note: c.note.clone(),
        note_error: c.note_error,
    }
}

fn plugin_card(p: &PluginRow) -> PluginCard {
    let by = if p.author.is_empty() {
        p.marketplace.as_str()
    } else {
        p.author.as_str()
    };
    let meta = if by.is_empty() {
        "Plugin".to_owned()
    } else {
        format!("Plugin · {by}")
    };
    PluginCard {
        kind: "plugin".into(),
        id: p.key.clone(),
        title: p.title.clone(),
        meta: meta.into(),
        description: p.description.clone(),
        category: title_case(&p.category).into(),
        icon: p.icon.clone(),
        has_icon: p.has_icon,
        verified: p.verified,
        busy: p.busy,
        installable: p.installable,
        public: false,
        note: p.note.clone(),
        note_error: false,
    }
}

fn pairs(cards: Vec<PluginCard>) -> Vec<PluginCardPair> {
    let mut out = Vec::with_capacity(cards.len().div_ceil(2));
    let mut iter = cards.into_iter();
    while let Some(left) = iter.next() {
        let right = iter.next();
        out.push(PluginCardPair {
            left,
            has_right: right.is_some(),
            right: right.unwrap_or_default(),
        });
    }
    out
}

fn find_connector(ui: &PluginsUi<'_>, id: &str) -> Option<ConnectorRow> {
    ui.get_connectors_yours()
        .iter()
        .chain(ui.get_connectors().iter())
        .find(|c| c.id.as_str() == id)
}

/// Rebuilds the Discover grid, the chip split and a live copy of the open connector sheet.
pub(super) fn push(ui: &PluginsUi<'_>) {
    let mut cards: Vec<PluginCard> = ui
        .get_connectors()
        .iter()
        .map(|c| connector_card(&c))
        .collect();
    cards.extend(ui.get_rows().iter().map(|p| plugin_card(&p)));
    ui.set_discover_pairs(ModelRc::new(VecModel::from(pairs(cards))));
    let categories: Vec<SharedString> = ui.get_categories().iter().collect();
    let split = categories.len().min(HEAD);
    ui.set_category_head(ModelRc::new(VecModel::from(categories[..split].to_vec())));
    ui.set_category_tail(ModelRc::new(VecModel::from(categories[split..].to_vec())));
    if ui.get_sheet_connector_open() {
        let id = ui.get_sheet_connector().id;
        if let Some(row) = find_connector(ui, &id) {
            ui.set_sheet_connector(row);
        }
    }
}

/// Opens the connector detail sheet for `id` (Installed chevron, Discover card).
pub(super) fn open_connector(window: &crate::ui::AppWindow, id: &str) {
    let ui = window.global::<PluginsUi>();
    if let Some(row) = find_connector(&ui, id) {
        ui.set_sheet_connector(row);
        ui.set_sheet_connector_open(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_fill_two_columns() {
        let card = |id: &str| PluginCard {
            id: id.into(),
            ..PluginCard::default()
        };
        let out = pairs(vec![card("a"), card("b"), card("c")]);
        assert_eq!(out.len(), 2);
        assert!(out[0].has_right);
        assert_eq!(out[1].left.id.as_str(), "c");
        assert!(!out[1].has_right);
        assert_eq!(title_case("developer tools"), "Developer tools");
    }
}
