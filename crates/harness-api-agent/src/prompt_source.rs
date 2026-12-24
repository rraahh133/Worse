use harness_config::PromptId;

pub trait PromptSource: Send + Sync {
    fn system_template(&self) -> String;
    /// The prompt of a headless run.
    fn task_template(&self) -> String;
}

pub struct ConfigPrompts;

impl PromptSource for ConfigPrompts {
    fn system_template(&self) -> String {
        harness_config::prompt(PromptId::ApiAgentSystem)
    }

    fn task_template(&self) -> String {
        harness_config::prompt(PromptId::ApiAgentTask)
    }
}
