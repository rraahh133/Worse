//! "Agent store" tab of the Agents page (`docs/plans/agent-store.md`). The hub owns the registry cache and the
//! installed agents; this module keeps the last listing, filters it by the search box and mirrors it into
//! `StoreUi`.

use std::cell::{Cell, RefCell};

use harness_core_api as api;
use slint::{ComponentHandle, SharedString};

use super::{model, with_state};
use crate::core::{StoreEvent, STORE_CUSTOM};
use crate::ui::{AppWindow, SignInMethod, StoreRow, StoreUi};

thread_local! {
    static LAST: RefCell<api::AgentStore> = RefCell::new(api::AgentStore::default());
    /// An `AddCustom` is on its way (the form closes when it succeeds).
    static ADDING: Cell<bool> = const { Cell::new(false) };
    /// Loaded logos by file path (logo, one-colour), so filtering does not reload the SVGs.
    static ICONS: RefCell<std::collections::HashMap<String, Option<(slint::Image, bool)>>> =
        RefCell::new(std::collections::HashMap::new());
}

/// The logo at `path` (an SVG the hub cached) and whether it is one-colour; `None` when it does not load.
fn icon(path: &str) -> Option<(slint::Image, bool)> {
    ICONS.with(|cache| {
        cache
            .borrow_mut()
            .entry(path.to_owned())
            .or_insert_with(|| {
                let image = slint::Image::load_from_path(std::path::Path::new(path)).ok()?;
                let text = std::fs::read_to_string(path).unwrap_or_default();
                Some((image, one_colour(&text)))
            })
            .clone()
    })
}

/// An SVG that only uses black (or `currentColor`), which would vanish on a dark theme.
fn one_colour(svg: &str) -> bool {
    let lower = svg.to_ascii_lowercase();
    let black = [
        "#000",
        "#000000",
        "black",
        "currentcolor",
        "#fff",
        "#ffffff",
        "white",
        "none",
    ];
    let mut colours = lower
        .split(['"', '\'', ';', ':', '=', ' ', '>'])
        .filter(|word| word.starts_with('#') || word.starts_with("rgb") || word.starts_with("hsl"));
    colours.all(|c| black.contains(&c.trim_end_matches(['/', ')'])))
}

fn send(op: api::AgentStoreOp) {
    crate::bridge::send(crate::core::Command::AgentStore(op));
}

fn refresh() {
    with_state(|s| s.window.global::<StoreUi>().set_loading(true));
    send(api::AgentStoreOp::List { refresh: true });
}

fn start(id: &str, op: api::AgentStoreOp, line: &str) {
    with_state(|s| {
        let ui = s.window.global::<StoreUi>();
        ui.set_busy_id(id.into());
        ui.set_progress(line.into());
        ui.set_failure_id(SharedString::new());
        ui.set_failure(SharedString::new());
    });
    send(op);
}

pub(super) fn wire(window: &AppWindow) {
    let ui = window.global::<StoreUi>();
    ui.on_refresh(refresh);
    ui.on_open(|| {
        with_state(|s| s.window.global::<StoreUi>().set_loading(true));
        send(api::AgentStoreOp::List { refresh: false });
    });
    ui.on_apply_filter(|| with_state(|s| show(&s.window.global::<StoreUi>())));
    ui.on_install(|id| {
        start(
            &id,
            api::AgentStoreOp::Install { id: id.to_string() },
            "Starting…",
        );
    });
    ui.on_uninstall(|id| {
        start(
            &id,
            api::AgentStoreOp::Uninstall { id: id.to_string() },
            "Removing…",
        );
    });
    ui.on_set_failover(|id, on| {
        send(api::AgentStoreOp::SetFailover {
            id: id.to_string(),
            on,
        });
    });
    ui.on_open_url(|url| crate::remote::open_url(&url));
    ui.on_set_env(|id, key, value| {
        send(api::AgentStoreOp::SetEnv {
            id: id.to_string(),
            key: key.to_string(),
            value: Some(value.to_string()),
        });
    });
    ui.on_remove_env(|id, key| {
        send(api::AgentStoreOp::SetEnv {
            id: id.to_string(),
            key: key.to_string(),
            value: None,
        });
    });
    ui.on_sign_in(|id, method| {
        with_state(|s| {
            let ui = s.window.global::<StoreUi>();
            ui.set_sign_in_id(id.clone());
            ui.set_sign_in_message(SharedString::new());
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
    ui.on_add_custom(add_custom);
}

fn add_custom() {
    let mut op = None;
    with_state(|s| {
        let ui = s.window.global::<StoreUi>();
        ui.set_custom_error(SharedString::new());
        op = Some(api::AgentStoreOp::AddCustom {
            id: ui.get_custom_id().trim().to_owned(),
            name: ui.get_custom_name().trim().to_owned(),
            program: ui.get_custom_program().trim().to_owned(),
            args: ui
                .get_custom_args()
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
        });
    });
    if let Some(op) = op {
        ADDING.with(|a| a.set(true));
        send(op);
    }
}

/// Applies the outcome of an `AddCustom`: error under the form, or close and clear it.
fn custom_done(ui: &StoreUi<'_>, failed: Option<&(String, String)>) {
    if !ADDING.with(|a| a.replace(false)) {
        return;
    }
    if let Some((_, error)) = failed.filter(|(id, _)| id == STORE_CUSTOM) {
        ui.set_custom_error(error.clone().into());
        return;
    }
    ui.set_custom_open(false);
    for set in [
        StoreUi::set_custom_id,
        StoreUi::set_custom_name,
        StoreUi::set_custom_program,
        StoreUi::set_custom_args,
    ] {
        set(ui, SharedString::new());
    }
}

fn show_sign_in(ui: &StoreUi<'_>, state: &api::SignInState) {
    ui.set_sign_in_id(state.id.clone().into());
    ui.set_sign_in_message(state.message.clone().unwrap_or_default().into());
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

/// Listing or progress from the hub.
pub fn event(event: StoreEvent) {
    with_state(|s| {
        let ui = s.window.global::<StoreUi>();
        match event {
            StoreEvent::Progress { id, line } => {
                if ui.get_busy_id().as_str() == id {
                    ui.set_progress(line.into());
                }
            }
            StoreEvent::Listing { result, failed } => {
                ui.set_loading(false);
                ui.set_busy_id(SharedString::new());
                custom_done(&ui, failed.as_ref());
                if let Some((id, error)) = failed.filter(|(id, _)| id != STORE_CUSTOM) {
                    if ui.get_sign_in_id().as_str() == id {
                        ui.set_sign_in_id(SharedString::new());
                    }
                    ui.set_failure_id(id.into());
                    ui.set_failure(error.into());
                }
                match result {
                    Ok(store) => {
                        if let Some(state) = &store.sign_in {
                            show_sign_in(&ui, state);
                        }
                        ui.set_error(store.error.clone().unwrap_or_default().into());
                        ui.set_platform(store.platform.clone().into());
                        ui.set_fetched(fetched(store.fetched_at).into());
                        LAST.with(|l| *l.borrow_mut() = store);
                        show(&ui);
                    }
                    Err(error) => ui.set_error(error.into()),
                }
            }
        }
    });
}

fn fetched(at: Option<i64>) -> String {
    let Some(at) = at else {
        return "Not loaded yet".into();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let minutes = (now - at).max(0) / 60_000;
    match minutes {
        0 => "Updated just now".into(),
        1 => "Updated 1 minute ago".into(),
        m if m < 120 => format!("Updated {m} minutes ago"),
        m => format!("Updated {} hours ago", m / 60),
    }
}

fn kind_label(kind: Option<api::StoreKind>) -> &'static str {
    match kind {
        Some(api::StoreKind::Binary) => "Binary",
        Some(api::StoreKind::Npx) => "npm",
        Some(api::StoreKind::Uvx) => "uv",
        None => "",
    }
}

fn initial(name: &str) -> String {
    name.chars()
        .find(char::is_ascii_alphanumeric)
        .map_or_else(|| "?".into(), |c| c.to_ascii_uppercase().to_string())
}

fn row(entry: &api::StoreEntry, installed: Option<&api::InstalledAgent>) -> StoreRow {
    // The agent's own logo (a small SVG the hub cached from the registry); the initial when there is none.
    let logo = entry.icon_path.as_deref().and_then(icon);
    StoreRow {
        id: entry.id.clone().into(),
        name: entry.name.clone().into(),
        initial: initial(&entry.name).into(),
        has_icon: logo.is_some(),
        icon_mono: logo.as_ref().is_some_and(|(_, mono)| *mono),
        icon: logo.map(|(image, _)| image).unwrap_or_default(),
        version: entry.version.clone().into(),
        description: entry.description.clone().into(),
        authors: entry.authors.join(", ").into(),
        license: entry.license.clone().unwrap_or_default().into(),
        repository: entry.repository.clone().unwrap_or_default().into(),
        website: entry.website.clone().unwrap_or_default().into(),
        kind: kind_label(installed.and_then(|i| i.kind).or(entry.kind)).into(),
        available: entry.available,
        reason: entry.unavailable_reason.clone().unwrap_or_default().into(),
        checksum: entry.checksum,
        host: entry.source_host.clone().unwrap_or_default().into(),
        configured_as: entry
            .configured_as
            .as_ref()
            .map(|a| a.0.clone())
            .unwrap_or_default()
            .into(),
        state: installed.map_or(0, |i| if i.loaded { 1 } else { 2 }),
        installed_version: installed
            .map(|i| i.version.clone())
            .unwrap_or_default()
            .into(),
        update: installed
            .and_then(|i| i.update.clone())
            .unwrap_or_default()
            .into(),
        failover: installed.is_some_and(|i| i.failover),
        custom: installed.is_some_and(|i| i.source == api::StoreSource::Custom),
        command: installed
            .map(|i| i.command.clone())
            .unwrap_or_default()
            .into(),
        env_keys: model(
            installed
                .map(|i| i.env_keys.iter().map(|k| k.clone().into()).collect())
                .unwrap_or_default(),
        ),
    }
}

/// An installed agent the registry no longer lists.
fn orphan(installed: &api::InstalledAgent) -> api::StoreEntry {
    api::StoreEntry {
        id: installed.id.0.clone(),
        name: installed.name.clone(),
        version: installed.version.clone(),
        description: if installed.source == api::StoreSource::Custom {
            "Custom ACP agent.".into()
        } else {
            "No longer listed in the ACP Registry.".into()
        },
        repository: None,
        website: None,
        authors: Vec::new(),
        license: None,
        icon_url: None,
        icon_path: None,
        kind: installed.kind,
        available: false,
        unavailable_reason: None,
        checksum: false,
        source_host: None,
        configured_as: None,
    }
}

fn show(ui: &StoreUi<'_>) {
    let query = ui.get_query().to_lowercase();
    let filter = ui.get_filter();
    LAST.with(|last| {
        let store = last.borrow();
        let installed_of = |id: &str| store.installed.iter().find(|i| i.id.0 == id);
        let orphans: Vec<api::StoreEntry> = store
            .installed
            .iter()
            .filter(|i| !store.entries.iter().any(|e| e.id == i.id.0))
            .map(orphan)
            .collect();
        let rows: Vec<StoreRow> = store
            .entries
            .iter()
            .chain(&orphans)
            .map(|e| row(e, installed_of(&e.id)))
            .filter(|r| match filter {
                1 => r.state > 0,
                2 => !r.update.is_empty(),
                _ => true,
            })
            .filter(|r| {
                query.trim().is_empty()
                    || [&r.name, &r.id, &r.description, &r.authors]
                        .iter()
                        .any(|f| f.to_lowercase().contains(query.trim()))
            })
            .collect();
        ui.set_total(i32::try_from(store.entries.len()).unwrap_or(i32::MAX));
        ui.set_installed(i32::try_from(store.installed.len()).unwrap_or(i32::MAX));
        ui.set_updates(
            i32::try_from(
                store
                    .installed
                    .iter()
                    .filter(|i| i.update.is_some())
                    .count(),
            )
            .unwrap_or(i32::MAX),
        );
        ui.set_restart_needed(store.installed.iter().any(|i| !i.loaded));
        ui.set_rows(model(rows));
    });
}
