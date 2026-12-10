//! The phone's Orchestra tab: limits and routing (settings `orchestra.*` plus the decision model in
//! `<home>/decision.json`), and the plan-limit actions of the Usage tab. Never returns a key: providers are
//! listed by id, label and model only.

use harness_agent_hub::decision;
use harness_settings::Settings;
use serde_json::{json, Value};

/// "No limit" of `orchestra.maxConcurrent` / `orchestra.maxNestedPerSubagent`.
pub(super) const NO_LIMIT: u16 = u16::MAX;
/// Value a limit takes when "No limit" is switched off (same as `OrLimit.after-unlimited` on the desktop).
const AFTER_UNLIMITED: u16 = 8;

pub(super) fn orchestra(s: &Settings) -> Value {
    let home = crate::startup::harness_home();
    let config = decision::load(&home);
    let providers: Vec<Value> = crate::settings::decision::providers(&home)
        .into_iter()
        .map(|(id, label, model)| json!({ "id": id, "label": label, "model": model }))
        .collect();
    let o = &s.orchestra;
    json!({
        "maxConcurrent": o.max_concurrent,
        "nestedSubagents": o.nested_subagents,
        "maxNestedPerSubagent": o.max_nested_per_subagent,
        "noLimit": NO_LIMIT,
        "afterUnlimited": AFTER_UNLIMITED,
        "defaultAgent": o.default_agent,
        "defaultMode": o.default_mode,
        "autoClaim": o.auto_claim,
        "instructions": o.instructions,
        "decision": {
            "provider": config.provider,
            "model": config.model,
            "delegation": config.delegation,
            "providers": providers,
        },
    })
}

/// `{provider?, model?, delegation?}`; the provider must be one of the listed ones (or empty = off).
pub(super) fn set_decision(value: &Value) -> Result<(), String> {
    let home = crate::startup::harness_home();
    let mut config = decision::load(&home);
    if let Some(provider) = value.get("provider") {
        let provider = provider
            .as_str()
            .ok_or_else(|| "provider must be text".to_owned())?
            .trim();
        let known = crate::settings::decision::providers(&home)
            .iter()
            .any(|(id, _, _)| id == provider);
        if !provider.is_empty() && !known {
            return Err(format!("unknown provider: {provider}"));
        }
        provider.clone_into(&mut config.provider);
    }
    if let Some(model) = value.get("model") {
        let model = model
            .as_str()
            .ok_or_else(|| "model must be text".to_owned())?
            .trim();
        if model.chars().count() > 200 || model.chars().any(char::is_control) {
            return Err("model id is not valid".to_owned());
        }
        model.clone_into(&mut config.model);
    }
    if let Some(on) = value.get("delegation") {
        config.delegation = on
            .as_bool()
            .ok_or_else(|| "delegation must be true or false".to_owned())?;
    }
    decision::save(&home, &config).map_err(|error| format!("could not save: {error}"))
}

/// `refresh_limits` / `redeem_codex_reset`: both run on the UI thread, where `plan_usage` keeps its state.
pub(super) fn action(name: &str) -> Result<Value, String> {
    let run: fn() = match name {
        "refresh_limits" => crate::plan_usage::refresh,
        "redeem_codex_reset" => crate::plan_usage::redeem_codex_reset,
        other => return Err(format!("{other} is not available")),
    };
    slint::invoke_from_event_loop(run).map_err(|error| error.to_string())?;
    Ok(json!({ "started": true }))
}
