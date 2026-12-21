//! Machine mode model: while computer use is on, a session can run on its own model and effort (Settings ›
//! Agents › Machine mode, e.g. a faster model: each computer-use step is one model call). The session's own
//! choice is kept in memory and comes back when Machine mode ends. Uses the same calls as the chat picker,
//! so the picker follows (`SessionOptionsChanged`).

use harness_core_api::{ConfigOption, HarnessCore, SessionConfigOptions, SessionId};

use super::Hub;
use crate::machine::{ModelVia, Saved};

/// Config option ids for the model (Claude Code ACP lists models there) and the effort.
const MODEL_OPTION: &str = "model";
const EFFORT_OPTION: &str = "effort";

/// Config option `id`, when the agent has it and (if it lists values) offers `value`.
fn option_with<'a>(
    config: &'a SessionConfigOptions,
    id: &str,
    value: &str,
) -> Option<&'a ConfigOption> {
    let option = config.options.iter().find(|o| o.id == id)?;
    let offered = option.values.is_empty() || option.values.iter().any(|v| v.value == value);
    offered.then_some(option)
}

impl Hub {
    /// Switches `session` to (or back from) the Machine mode model and effort of its agent.
    pub(super) async fn switch_machine_model(&self, session: &SessionId, on: bool) {
        let result = if on {
            self.enter_machine_model(session).await
        } else {
            self.leave_machine_model(session).await
        };
        if let Err(error) = result {
            tracing::warn!(%error, %session, on, "machine mode model switch failed");
        }
    }

    async fn enter_machine_model(&self, session: &SessionId) -> harness_core_api::ApiResult<()> {
        let models = self.list_models(session.clone()).await?;
        let defaults = self
            .ctx
            .live()
            .config
            .agent_defaults
            .get(&models.agent)
            .cloned();
        let Some(defaults) = defaults else {
            return Ok(());
        };
        if defaults.machine_model.is_none() && defaults.machine_effort.is_none() {
            return Ok(());
        }
        let config = self.list_config_options(session.clone()).await?;
        let mut saved = Saved::default();
        if let Some(target) = defaults.machine_model.filter(|m| !m.is_empty()) {
            let in_list = models.known && models.available.iter().any(|m| m.id == target);
            let via = if in_list {
                Some((ModelVia::List, models.current.clone()))
            } else {
                option_with(&config, MODEL_OPTION, &target)
                    .map(|o| (ModelVia::Config, o.current.clone()))
            };
            if let Some((via, current)) = via {
                if current.as_deref() != Some(target.as_str()) {
                    saved.model = current.map(|c| (via, c));
                    self.set_model_via(session, via, target).await?;
                }
            }
        }
        if let Some(target) = defaults.machine_effort.filter(|e| !e.is_empty()) {
            if let Some(current) =
                option_with(&config, EFFORT_OPTION, &target).map(|o| o.current.clone())
            {
                if current.as_deref() != Some(target.as_str()) {
                    saved.effort = current;
                    self.set_config_option(session.clone(), EFFORT_OPTION.into(), target)
                        .await?;
                }
            }
        }
        if saved.model.is_some() || saved.effort.is_some() {
            self.ctx.machine.keep(session.as_str(), saved);
        }
        Ok(())
    }

    async fn leave_machine_model(&self, session: &SessionId) -> harness_core_api::ApiResult<()> {
        let Some(saved) = self.ctx.machine.take_saved(session.as_str()) else {
            return Ok(());
        };
        if let Some((via, model)) = saved.model {
            self.set_model_via(session, via, model).await?;
        }
        if let Some(effort) = saved.effort {
            self.set_config_option(session.clone(), EFFORT_OPTION.into(), effort)
                .await?;
        }
        Ok(())
    }

    async fn set_model_via(
        &self,
        session: &SessionId,
        via: ModelVia,
        model: String,
    ) -> harness_core_api::ApiResult<()> {
        match via {
            ModelVia::List => self.set_model(session.clone(), model).await,
            ModelVia::Config => {
                self.set_config_option(session.clone(), MODEL_OPTION.into(), model)
                    .await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_core_api::{AgentId, ConfigValue};

    fn config(values: &[&str]) -> SessionConfigOptions {
        SessionConfigOptions {
            agent: AgentId::new("a"),
            known: true,
            options: vec![ConfigOption {
                id: "effort".into(),
                name: "Effort".into(),
                description: None,
                category: None,
                current: Some("high".into()),
                values: values
                    .iter()
                    .map(|v| ConfigValue {
                        value: (*v).into(),
                        name: (*v).into(),
                        description: None,
                    })
                    .collect(),
            }],
        }
    }

    #[test]
    fn only_offered_values_are_used() {
        let c = config(&["low", "high"]);
        assert_eq!(
            option_with(&c, "effort", "low").and_then(|o| o.current.as_deref()),
            Some("high")
        );
        assert!(option_with(&c, "effort", "max").is_none());
        assert!(option_with(&c, "model", "x").is_none());
        assert_eq!(
            option_with(&config(&[]), "effort", "anything").and_then(|o| o.current.clone()),
            Some("high".into())
        );
    }
}
