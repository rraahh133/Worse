use super::*;

#[test]
fn parse_and_validate() {
    let mut adv = Advertised::default();
    let changed = adv.merge_response(&json!({
        "sessionId": "x",
        "modes": {"currentModeId": "default", "availableModes": [{"id": "default", "name": "D"}, {"id": "plan", "name": "P"}]},
        "models": {"currentModelId": "m1", "availableModels": [{"modelId": "m1", "name": "M1"}]},
        "configOptions": [{"id": "effort", "name": "E", "currentValue": "low", "options": [{"value": "low", "name": "low"}, {"value": "high", "name": "high"}]}]
    }));
    assert!(changed);
    assert!(!adv.clone().merge_response(&json!({"sessionId": "x", "modes": {"currentModeId": "default", "availableModes": [{"id": "default", "name": "D"}, {"id": "plan", "name": "P"}]}})));
    assert!(PrefChange::Mode("plan".into()).validate(&adv).is_ok());
    assert!(PrefChange::Mode("nope".into()).validate(&adv).is_err());
    assert!(PrefChange::Config("effort".into(), "high".into())
        .validate(&adv)
        .is_ok());
    assert!(PrefChange::Config("effort".into(), "max".into())
        .validate(&adv)
        .is_err());
    assert!(
        adv.merge_update(&json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"}))
    );
    let prefs = Prefs {
        model: Some("m1".into()),
        ..Prefs::default()
    };
    let defaults = AgentDefaults {
        mode: Some("plan".into()),
        ..AgentDefaults::default()
    };
    let target = prefs.over_defaults(Some(&defaults));
    let calls = target.calls_from(&Prefs::default(), "n");
    assert_eq!(calls.len(), 2);
    assert_eq!(target.calls_from(&target, "n").len(), 0);
    let view = config_view(AgentId::new("a"), &adv, &Prefs::default(), None);
    assert_eq!(view.options[0].current.as_deref(), Some("low"));
}

#[test]
fn a_loaded_session_gets_the_default_mode_unless_one_is_in_effect() {
    let defaults = AgentDefaults {
        mode: Some("agent-full-access".into()),
        model: Some("m1".into()),
        ..AgentDefaults::default()
    };
    let mode = |own: Option<&str>, applied: Option<&str>| {
        let prefs = |mode: Option<&str>| Prefs {
            mode: mode.map(Into::into),
            ..Prefs::default()
        };
        let target = prefs(own).over_default_mode(Some(&defaults), &prefs(applied));
        assert_eq!(target.model, None);
        target.mode
    };
    assert_eq!(mode(None, None).as_deref(), Some("agent-full-access"));
    assert_eq!(mode(Some("read-only"), None).as_deref(), Some("read-only"));
    assert_eq!(mode(None, Some("plan")), None);
}

#[test]
fn session_model_beats_default_model_config() {
    // 会话选 Sonnet，默认设置 config "model"=opus：不能再发 opus 覆盖。
    let prefs = Prefs {
        model: Some("sonnet".into()),
        ..Prefs::default()
    };
    let mut defaults = AgentDefaults::default();
    defaults.config.insert("model".into(), "opus".into());
    defaults.config.insert("effort".into(), "medium".into());
    let target = prefs.over_defaults(Some(&defaults));
    let calls = target.calls_from(&Prefs::default(), "n");
    assert!(calls
        .iter()
        .all(|(_, p)| p.get("value").and_then(Value::as_str) != Some("opus")));
    assert_eq!(calls.len(), 2);
    let mut own = Prefs::default();
    PrefChange::Config("model".into(), "opus".into()).apply(&mut own);
    PrefChange::Model("sonnet".into()).apply(&mut own);
    assert!(own.config.is_empty() && own.model.as_deref() == Some("sonnet"));
}

#[test]
fn reads_model_switched_by_the_agent() {
    // current_model_update（两种字段名）和带 "model" 选项的 config_option_update 都解析出新模型。
    assert_eq!(
        model_from_update(
            &json!({"sessionUpdate": "current_model_update", "currentModelId": "opus-4-8"})
        ),
        Some("opus-4-8".into())
    );
    assert_eq!(
        model_from_update(&json!({"sessionUpdate": "current_model_update", "modelId": "opus-4-8"})),
        Some("opus-4-8".into())
    );
    assert_eq!(
        model_from_update(&json!({"sessionUpdate": "config_option_update",
            "configOptions": [{"id": "effort", "currentValue": "high"}, {"id": "model", "currentValue": "opus-4-8"}]})),
        Some("opus-4-8".into())
    );
    assert_eq!(
        model_from_update(
            &json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"})
        ),
        None
    );
    // merge_update 跟上 agent 换的模型。
    let mut adv = Advertised::default();
    assert!(adv.merge_update(
        &json!({"sessionUpdate": "current_model_update", "currentModelId": "opus-4-8"})
    ));
    assert_eq!(adv.current_model.as_deref(), Some("opus-4-8"));
}
