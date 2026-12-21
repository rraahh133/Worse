//! Agents page: cards, connection tests, and the hub overview / option rows behind them.

use super::agents_modes::{
    build_mode_choices, can_one_click_install, install_command, status_kind, summary_mode_label,
};
use super::util::opt;
use super::{
    agy, api, model, sv, with_state, AgentCard, AgentOptions, AgentsUi, AppWindow, ComponentHandle,
    Req, SelectOption, State, Value,
};
use slint::SharedString;

static APPLIED: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> =
    std::sync::Mutex::new(None);

/// Custom programs the running hub was started with (agent id → path, "" = PATH).
pub fn programs_applied(map: std::collections::HashMap<String, String>) {
    *APPLIED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(map);
}

/// What a hub start applied for one agent: its custom adapter path plus, when the adapter takes one, its
/// CLI path (only Claude's adapter does; Codex's CLI path is used for sign-in only).
pub fn launch_key(id: &str, program: &str, cli: &str) -> String {
    if cli.is_empty() || super::agent_login::cli_env(id).is_none() {
        program.to_owned()
    } else {
        format!("{program}\n{cli}")
    }
}

fn restart_needed(id: &str, wanted: &str) -> bool {
    APPLIED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .is_some_and(|map| map.get(id).map_or("", String::as_str) != wanted)
}

/// Agent id behind an agy account row: the default account is the base `agy`.
pub(super) fn agy_agent_id(account: &str) -> String {
    if account == "default" {
        "agy".to_owned()
    } else {
        format!("agy-account-{account}")
    }
}

impl State {
    /// Mirrors `agents.<id>.enabled` into the account rows after a settings change.
    fn sync_account_switches(&self) {
        use slint::Model;
        let ui = self.window.global::<AgentsUi>();
        let claude = ui.get_accounts();
        for i in 0..claude.row_count() {
            if let Some(mut row) = claude.row_data(i) {
                let on = self.settings.agent(row.id.as_str()).enabled;
                if row.enabled != on {
                    row.enabled = on;
                    claude.set_row_data(i, row);
                }
            }
        }
        let agy = ui.get_agy_accounts();
        for i in 0..agy.row_count() {
            if let Some(mut row) = agy.row_data(i) {
                let on = self.settings.agent(&agy_agent_id(row.id.as_str())).enabled;
                if row.enabled != on {
                    row.enabled = on;
                    agy.set_row_data(i, row);
                }
            }
        }
    }

    // ---- agents ------------------------------------------------------------------------------------------

    pub(super) fn refresh_agents_data(&self) {
        self.send(Req::Agents(
            self.agents.iter().map(|a| a.0.clone()).collect(),
        ));
        crate::bridge::request_agent_options();
        crate::bridge::send(crate::core::Command::AgentsOverview);
        crate::bridge::send(crate::core::Command::Accounts(
            crate::core::AccountsCall::List,
        ));
        crate::bridge::send(crate::core::Command::Providers(
            crate::core::ProvidersCall::List,
        ));
        agy::refresh();
        self.refresh_cards();
    }

    fn build_card(&self, id: &str, name: &str, installed: bool) -> AgentCard {
        let prefs = self.settings.agent(id);
        let empty = AgentOptions::default();
        let opts = self.options.get(id).unwrap_or(&empty);
        let options = |list: &[(String, String)]| {
            model(
                list.iter()
                    .map(|(opt_id, label)| SelectOption {
                        id: sv(opt_id),
                        label: sv(label),
                    })
                    .collect(),
            )
        };
        let label = |list: &[(String, String)], current: &Option<String>| {
            current.as_ref().map_or_else(String::new, |c| {
                list.iter()
                    .find(|(opt_id, _)| opt_id == c)
                    .map_or_else(|| c.clone(), |(_, l)| l.clone())
            })
        };
        let (program, args, env) = self.launch.get(id).cloned().unwrap_or_default();
        let custom = prefs.program.clone().unwrap_or_default().trim().to_owned();
        let cli = prefs.cli_path.clone().unwrap_or_default().trim().to_owned();
        let adapter_missing = !installed && self.adapter_missing.contains(id);
        let auth = self
            .overview
            .get(id)
            .map(|o| o.1)
            .or_else(|| self.auth.get(id).copied())
            .unwrap_or(2);
        let status = status_kind(installed, adapter_missing, prefs.enabled, auth);
        let model_text = label(&opts.models, &prefs.default_model);
        let approval_text = summary_mode_label(&opts.modes, prefs.default_mode.as_deref());
        let summary = if !installed {
            if adapter_missing {
                "CLI found · ACP adapter needed".to_string()
            } else {
                "Not installed on this computer".to_string()
            }
        } else if status == 1 {
            "Installed · Sign in to start new sessions".to_string()
        } else if model_text.is_empty() {
            approval_text
        } else {
            format!("{model_text} · {approval_text}")
        };
        let (pkg, hint) = self
            .install_meta
            .get(id)
            .map_or((None, None), |(p, h)| (p.as_deref(), h.as_deref()));
        let install_cmd = install_command(id, pkg, hint);
        let account = id.starts_with("agy-account-")
            || (!matches!(id, "claude-code" | "codex" | "opencode")
                && self.accounts.iter().any(|a| a.id.0 == id));
        AgentCard {
            id: sv(id),
            name: sv(name),
            installed,
            adapter_missing,
            account,
            status_kind: status,
            summary: sv(&summary),
            version: sv(self.overview.get(id).map_or("", |o| o.0.as_str())),
            auth,
            enabled: prefs.enabled,
            mode: sv(opt(prefs.default_mode.as_ref())),
            model: sv(opt(prefs.default_model.as_ref())),
            effort: sv(opt(prefs.default_effort.as_ref())),
            modes: options(&opts.modes),
            mode_choices: model(build_mode_choices(&opts.modes)),
            models: options(&opts.models),
            efforts: options(&opts.efforts),
            mode_label: sv(label(&opts.modes, &prefs.default_mode)),
            model_label: sv(&model_text),
            effort_label: sv(label(&opts.efforts, &prefs.default_effort)),
            machine_model: sv(opt(prefs.machine_model.as_ref())),
            machine_effort: sv(opt(prefs.machine_effort.as_ref())),
            machine_model_label: sv(label(&opts.models, &prefs.machine_model)),
            machine_effort_label: sv(label(&opts.efforts, &prefs.machine_effort)),
            program: sv(if custom.is_empty() {
                program
            } else {
                custom.clone()
            }),
            custom_program: !custom.is_empty(),
            restart: restart_needed(id, &launch_key(id, &custom, &cli)),
            cli_path: sv(&cli),
            args: sv(args),
            env: sv(env),
            install_hint: sv(hint.unwrap_or_default()),
            install_cmd: sv(&install_cmd),
            can_install: can_one_click_install(id, adapter_missing),
            test_state: self.tests.get(id).map_or(0, |t| t.0),
            test_latency: self.tests.get(id).map_or(0, |t| t.1),
            test_error: sv(self.tests.get(id).map_or("", |t| t.2.as_str())),
        }
    }

    pub(super) fn refresh_cards(&self) {
        let cards: Vec<AgentCard> = self
            .agents
            .iter()
            .map(|(id, name, installed)| self.build_card(id, name, *installed))
            .collect();
        let first_installed = cards
            .iter()
            .find(|c| c.installed && !c.account)
            .map(|c| c.id.clone())
            .unwrap_or_default();
        let ui = self.window.global::<AgentsUi>();
        ui.set_first_installed_id(first_installed);
        ui.set_cards(model(cards));
        crate::orchestra::publish_executor(&self.window);
        self.sync_account_switches();
        let disabled: Vec<String> = self
            .agents
            .iter()
            .filter(|(id, _, _)| !self.settings.agent(id).enabled)
            .map(|(id, _, _)| id.clone())
            .collect();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            crate::bridge::set_disabled_agents(disabled);
        });
    }

    pub(super) fn agents_loaded(
        &mut self,
        auth: Vec<(String, i32)>,
        launch: Vec<(String, String, String, String)>,
    ) {
        self.auth = auth.into_iter().collect();
        self.launch = launch
            .into_iter()
            .map(|(id, program, args, env)| (id, (program, args, env)))
            .collect();
        self.refresh_cards();
    }
}

/// Agent list from the core (bridge): (id, display name, installed).
pub fn agents_changed(list: Vec<(String, String, bool)>) {
    with_state(|s| {
        s.agents = list;
        s.refresh_cards();
    });
}

/// Hub Agents overview rows (version, login presence).
pub fn agents_overview(rows: Vec<api::AgentOverview>) {
    with_state(|s| {
        s.adapter_missing = rows
            .iter()
            .filter(|r| r.adapter_missing)
            .map(|r| r.id.0.clone())
            .collect();
        s.install_meta = rows
            .iter()
            .map(|r| {
                (
                    r.id.0.clone(),
                    (r.adapter_package.clone(), r.install_hint.clone()),
                )
            })
            .collect();
        s.overview = rows
            .into_iter()
            .map(|r| {
                let auth = match r.auth {
                    api::AuthPresence::Present => 0,
                    api::AuthPresence::Absent => 1,
                    api::AuthPresence::Unknown => 2,
                };
                (r.id.0, (r.version.unwrap_or_default(), auth))
            })
            .collect();
        s.refresh_cards();
    });
}

/// Result of a connection test started from the Agents page.
pub fn agent_tested(result: api::AgentTestResult) {
    with_state(|s| {
        let state = if result.ok { 2 } else { 3 };
        let latency = i32::try_from(result.latency_ms).unwrap_or(i32::MAX);
        s.tests.insert(
            result.agent.0,
            (state, latency, result.error.unwrap_or_default()),
        );
        s.refresh_cards();
    });
}

/// Mode / model / effort lists of one agent (hub `agent_options`).
#[allow(clippy::similar_names)] // modes / models are the protocol's names.
pub fn agent_options(
    agent: &str,
    modes: Vec<(String, String)>,
    models: Vec<(String, String)>,
    efforts: Vec<(String, String)>,
) {
    with_state(|s| {
        s.options.insert(
            agent.to_string(),
            AgentOptions {
                modes,
                models,
                efforts,
            },
        );
        s.refresh_cards();
    });
}

pub(super) fn wire(window: &AppWindow) {
    let agents = window.global::<AgentsUi>();
    agents.on_set_enabled(|id, on| {
        with_state(|s| s.patch(&format!("agents.{id}.enabled"), Value::from(on)));
    });
    agents.on_set_default(|id, field, value| {
        // "" = the menu's "Agent default" row: clear the stored default (null), never store an empty id.
        let value = if value.is_empty() {
            Value::Null
        } else {
            Value::from(value.as_str())
        };
        with_state(|s| s.patch(&format!("agents.{id}.{field}"), value));
    });
    agents.on_refresh(|| with_state(|s| s.refresh_agents_data()));
    agents.on_open_agent_detail(|id| {
        with_state(|s| {
            let ui = s.window.global::<AgentsUi>();
            ui.set_selected_agent(id.clone());
            ui.set_open_agent(id);
            ui.set_view(sv("detail"));
        });
    });
    agents.on_open_view(|view| {
        with_state(|s| {
            let ui = s.window.global::<AgentsUi>();
            ui.set_selected_agent(SharedString::new());
            ui.set_view(view);
        });
    });
    agents.on_close_view(|| {
        with_state(|s| {
            let ui = s.window.global::<AgentsUi>();
            ui.set_view(SharedString::new());
            ui.set_selected_agent(SharedString::new());
        });
    });
    let weak = window.as_weak();
    agents.on_copy_command(move |text| {
        if let Some(w) = weak.upgrade() {
            w.invoke_copy_text(text);
        }
    });
    agents.on_pick_program(|id| {
        let id = id.to_string();
        // 文件选择框会阻塞，放到独立线程；选中的路径作为设置写回。
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new();
            if cfg!(windows) {
                dialog = dialog.add_filter("Programs", &["exe", "cmd", "bat"]);
            }
            if let Some(path) = dialog.pick_file() {
                // 修复：在适配器路径里选了 Claude/Codex CLI（如 /usr/lib/claude-code/claude），适配器被替换成不会说 ACP
                // 的程序，连接测试一直 "Checking"；现在 CLI 存到 cliPath，适配器保持不变。
                let key = if super::agent_login::is_agent_cli(&id, &path) {
                    "cliPath"
                } else {
                    "program"
                };
                let path = path.to_string_lossy().into_owned();
                let _ = slint::invoke_from_event_loop(move || {
                    with_state(|s| s.patch(&format!("agents.{id}.{key}"), Value::from(path)));
                });
            }
        });
    });
    agents.on_clear_program(|id| {
        with_state(|s| s.patch(&format!("agents.{id}.program"), Value::Null));
    });
    agents.on_clear_cli_path(|id| {
        with_state(|s| s.patch(&format!("agents.{id}.cliPath"), Value::Null));
    });
    agents.on_test(|id| {
        with_state(|s| {
            s.tests.insert(id.to_string(), (1, 0, String::new()));
            s.refresh_cards();
        });
        crate::bridge::send(crate::core::Command::TestAgent(id.to_string()));
    });
}
