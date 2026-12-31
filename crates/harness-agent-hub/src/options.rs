//! Agent modes / models / config options (spec phase-9-parity.md §9.1.5): what agents advertise (cached per
//! agent), what a session chose (`session_prefs`), and how both combine into the API views.

use std::collections::BTreeMap;

use harness_core_api::{
    AgentDefaults, AgentId, ApiError, ApiResult, ConfigOption, ConfigValue, ModeInfo, ModelInfo,
    SessionConfigOptions, SessionModels, SessionModes,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Store `settings` key prefix of the advertisement cache.
pub(crate) const CACHE_PREFIX: &str = "agent_options:";

/// What one agent advertised last (`None` = never advertised that part).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Advertised {
    pub modes: Option<Vec<ModeInfo>>,
    pub current_mode: Option<String>,
    pub models: Option<Vec<ModelInfo>>,
    pub current_model: Option<String>,
    pub config: Option<Vec<ConfigOption>>,
}

impl Advertised {
    /// Merges the parts present in an ACP `session/new` / `session/load` response. Returns true when anything
    /// changed.
    pub(crate) fn merge_response(&mut self, result: &Value) -> bool {
        let before = self.clone();
        if let Some(modes) = result.get("modes").filter(|v| v.is_object()) {
            self.modes = Some(
                list(modes, "availableModes")
                    .filter_map(|m| {
                        Some(ModeInfo {
                            id: str_of(m, "id")?,
                            name: str_of(m, "name").unwrap_or_default(),
                            description: str_of(m, "description"),
                        })
                    })
                    .collect(),
            );
            self.current_mode = str_of(modes, "currentModeId");
        }
        if let Some(models) = result.get("models").filter(|v| v.is_object()) {
            self.models = Some(
                list(models, "availableModels")
                    .filter_map(|m| {
                        Some(ModelInfo {
                            id: str_of(m, "modelId").or_else(|| str_of(m, "id"))?,
                            name: str_of(m, "name").unwrap_or_default(),
                            description: str_of(m, "description"),
                        })
                    })
                    .collect(),
            );
            self.current_model = str_of(models, "currentModelId");
        }
        if let Some(options) = result.get("configOptions").filter(|v| v.is_array()) {
            self.config = Some(parse_config(options));
        }
        *self != before
    }

    /// Applies a `session/update` (`current_mode_update`, `config_option_update`). Returns true when changed.
    pub(crate) fn merge_update(&mut self, update: &Value) -> bool {
        let before = self.clone();
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("current_mode_update") => {
                self.current_mode = str_of(update, "currentModeId");
            }
            // 修复：模型被 agent 自己换掉时（例如 Claude Code 命中 safeguard 回退到另一个模型）也要跟上，
            // 否则 UI 的模型下拉还停在旧模型。
            Some("current_model_update") => {
                self.current_model =
                    str_of(update, "currentModelId").or_else(|| str_of(update, "modelId"));
            }
            Some("config_option_update") => {
                if let Some(options) = update.get("configOptions").filter(|v| v.is_array()) {
                    self.config = Some(parse_config(options));
                }
            }
            _ => {}
        }
        *self != before
    }
}

fn str_of(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn parse_config(options: &Value) -> Vec<ConfigOption> {
    options
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| {
            Some(ConfigOption {
                id: str_of(o, "id")?,
                name: str_of(o, "name").unwrap_or_default(),
                description: str_of(o, "description"),
                category: str_of(o, "category"),
                current: str_of(o, "currentValue").or_else(|| str_of(o, "current")),
                values: list(o, "options")
                    .chain(list(o, "values"))
                    .filter_map(|v| {
                        Some(ConfigValue {
                            value: str_of(v, "value").or_else(|| str_of(v, "id"))?,
                            name: str_of(v, "name")
                                .or_else(|| str_of(v, "label"))
                                .unwrap_or_default(),
                            description: str_of(v, "description"),
                        })
                    })
                    .collect(),
            })
        })
        .collect()
}

/// Config option id under which newer agents (Claude Code ACP) list their models.
pub(crate) const MODEL_OPTION: &str = "model";

/// The model id an agent-sent `session/update` switches to, if any: a `current_model_update`, or a
/// `config_option_update` that carries the "model" option. Used to follow a model the agent changed
/// on its own (e.g. a safeguard fallback to another model) into the session's model pref.
pub(crate) fn model_from_update(update: &Value) -> Option<String> {
    match update.get("sessionUpdate").and_then(Value::as_str) {
        Some("current_model_update") => {
            str_of(update, "currentModelId").or_else(|| str_of(update, "modelId"))
        }
        Some("config_option_update") => update
            .get("configOptions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|o| str_of(o, "id").as_deref() == Some(MODEL_OPTION))
            .and_then(|o| str_of(o, "currentValue")),
        _ => None,
    }
}

/// A session's own choices for one agent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Prefs {
    pub mode: Option<String>,
    pub model: Option<String>,
    pub config: BTreeMap<String, String>,
}

impl Prefs {
    /// `self` over `defaults` (for a fresh native session).
    pub(crate) fn over_defaults(&self, defaults: Option<&AgentDefaults>) -> Prefs {
        let Some(defaults) = defaults else {
            return self.clone();
        };
        // 修复：会话选了 Sonnet（set_model），默认设置里 config "model"=opus 仍被追加发送，最后一条覆盖了会话的选择，
        // 实际跑的是 Opus。会话自己选了模型（任一通道）时，默认的模型两种形式都不再发送。
        let own_model = self.model.is_some() || self.config.contains_key(MODEL_OPTION);
        let mut config = defaults.config.clone();
        if own_model {
            config.remove(MODEL_OPTION);
        }
        config.extend(self.config.clone());
        let model = if own_model {
            self.model.clone()
        } else {
            defaults.model.clone()
        };
        Prefs {
            mode: self.mode.clone().or_else(|| defaults.mode.clone()),
            model,
            config,
        }
    }

    /// `self` for a native session that goes on: it keeps its state, except the mode while none is in effect yet.
    pub(crate) fn over_default_mode(
        mut self,
        defaults: Option<&AgentDefaults>,
        applied: &Prefs,
    ) -> Prefs {
        // 修复：Codex 适配器每次 session/load 都回到自带的 Auto review（沙箱 + Guardian 审查），而界面仍显示默认的
        // Full access。重新加载后会话自己没选过模式时，补发默认模式；代理运行中自己切换的模式（applied）不覆盖。
        if self.mode.is_none() && applied.mode.is_none() {
            self.mode = defaults.and_then(|d| d.mode.clone());
        }
        self
    }

    /// ACP calls that bring a native session from `applied` to `self` (only the differing values).
    pub(crate) fn calls_from(&self, applied: &Prefs, native: &str) -> Vec<(&'static str, Value)> {
        let mut calls = Vec::new();
        if let Some(mode) = self
            .mode
            .as_ref()
            .filter(|m| applied.mode.as_ref() != Some(*m))
        {
            calls.push((
                "session/set_mode",
                json!({"sessionId": native, "modeId": mode}),
            ));
        }
        if let Some(model) = self
            .model
            .as_ref()
            .filter(|m| applied.model.as_ref() != Some(*m))
        {
            calls.push((
                "session/set_model",
                json!({"sessionId": native, "modelId": model}),
            ));
        }
        for (id, value) in &self.config {
            if applied.config.get(id) != Some(value) {
                calls.push((
                    "session/set_config_option",
                    json!({"sessionId": native, "configId": id, "value": value}),
                ));
            }
        }
        calls
    }
}

/// One `set_*` request.
#[derive(Debug, Clone)]
pub(crate) enum PrefChange {
    Mode(String),
    Model(String),
    Config(String, String),
}

impl PrefChange {
    /// Validates against what the agent advertised (unknown lists accept anything).
    pub(crate) fn validate(&self, advertised: &Advertised) -> ApiResult<()> {
        let bad = |what: String| Err(ApiError::InvalidArgument(what));
        match self {
            Self::Mode(id) => match &advertised.modes {
                Some(modes) if !modes.iter().any(|m| &m.id == id) => {
                    bad(format!("unknown mode {id}"))
                }
                _ if id.trim().is_empty() => bad("mode id is empty".into()),
                _ => Ok(()),
            },
            Self::Model(id) => match &advertised.models {
                Some(models) if !models.iter().any(|m| &m.id == id) => {
                    bad(format!("unknown model {id}"))
                }
                _ if id.trim().is_empty() => bad("model id is empty".into()),
                _ => Ok(()),
            },
            Self::Config(id, value) => {
                let Some(options) = &advertised.config else {
                    return if id.trim().is_empty() {
                        bad("config option id is empty".into())
                    } else {
                        Ok(())
                    };
                };
                let Some(option) = options.iter().find(|o| &o.id == id) else {
                    return bad(format!("unknown config option {id}"));
                };
                if !option.values.is_empty() && !option.values.iter().any(|v| &v.value == value) {
                    return bad(format!("invalid value {value} for {id}"));
                }
                Ok(())
            }
        }
    }

    pub(crate) fn apply(&self, prefs: &mut Prefs) {
        match self {
            Self::Mode(id) => prefs.mode = Some(id.clone()),
            // 模型的两种形式（set_model / config "model"）只保留最新的一种，否则旧值会在下一个新会话里覆盖新选择。
            Self::Model(id) => {
                prefs.model = Some(id.clone());
                prefs.config.remove(MODEL_OPTION);
            }
            Self::Config(id, value) => {
                if id == MODEL_OPTION {
                    prefs.model = None;
                }
                prefs.config.insert(id.clone(), value.clone());
            }
        }
    }

    /// `(kind, key, value)` row of `session_prefs`.
    pub(crate) fn row(&self) -> (&'static str, &str, &str) {
        match self {
            Self::Mode(id) => ("mode", "", id),
            Self::Model(id) => ("model", "", id),
            Self::Config(id, value) => ("config", id, value),
        }
    }
}

/// API views of one (agent, session prefs, defaults).
pub(crate) fn modes_view(
    agent: AgentId,
    advertised: &Advertised,
    prefs: &Prefs,
    defaults: Option<&AgentDefaults>,
) -> SessionModes {
    SessionModes {
        current: prefs
            .mode
            .clone()
            .or_else(|| defaults.and_then(|d| d.mode.clone()))
            .or_else(|| advertised.current_mode.clone()),
        available: advertised.modes.clone().unwrap_or_default(),
        known: advertised.modes.is_some(),
        agent,
    }
}

pub(crate) fn models_view(
    agent: AgentId,
    advertised: &Advertised,
    prefs: &Prefs,
    defaults: Option<&AgentDefaults>,
) -> SessionModels {
    SessionModels {
        current: prefs
            .model
            .clone()
            .or_else(|| defaults.and_then(|d| d.model.clone()))
            .or_else(|| advertised.current_model.clone()),
        available: advertised.models.clone().unwrap_or_default(),
        known: advertised.models.is_some(),
        agent,
    }
}

pub(crate) fn config_view(
    agent: AgentId,
    advertised: &Advertised,
    prefs: &Prefs,
    defaults: Option<&AgentDefaults>,
) -> SessionConfigOptions {
    let options = advertised
        .config
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|mut o| {
            let own_model = o.id == MODEL_OPTION && prefs.model.is_some();
            if let Some(v) = prefs
                .config
                .get(&o.id)
                .or(prefs.model.as_ref().filter(|_| own_model))
                .or_else(|| defaults.and_then(|d| d.config.get(&o.id)))
            {
                o.current = Some(v.clone());
            }
            o
        })
        .collect();
    SessionConfigOptions {
        agent,
        options,
        known: advertised.config.is_some(),
    }
}

#[cfg(test)]
mod tests;
