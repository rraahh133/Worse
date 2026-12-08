//! `/btw`: a side question about the conversation, answered in a throwaway ACP session of the session's
//! sticky agent. The running turn, the queue and the transcript stay untouched; nothing is stored.

use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use super::{json, AgentId, ApiError, ApiResult, Hub, SessionCmd, SessionId, Value};
use crate::acp::{AcpConnection, Inbound, RouteSink};
use crate::catchup::{history_budget, render_history, ContextTurn, ToolDigest};

/// Longest a side question may take.
const ANSWER_WAIT: Duration = Duration::from_secs(180);

const INSTRUCTION: &str = "The user asks a quick side question (\"by the way\") about the conversation below, \
while that conversation keeps running elsewhere. Answer it briefly and directly from the conversation. \
Do not call tools, do not edit files and do not continue the conversation's task: only answer the question.";

impl Hub {
    pub(super) async fn do_side_question(
        &self,
        session_id: SessionId,
        question: String,
    ) -> ApiResult<String> {
        self.check_open()?;
        let question = question.trim().to_owned();
        if question.is_empty() {
            return Err(ApiError::InvalidArgument("usage: /btw <question>".into()));
        }
        let detail = self.ask(&session_id, SessionCmd::Snapshot).await?;
        let agent = detail.summary.active_agent.clone();
        let turns: Vec<ContextTurn> = detail
            .turns
            .iter()
            .filter(|t| !t.user_text.is_empty() || !t.assistant_text.is_empty())
            .map(|t| ContextTurn {
                seq: t.seq,
                agent: t
                    .agent
                    .as_ref()
                    .map_or_else(String::new, |a| self.ctx.display_name(a)),
                user: t.user_text.clone(),
                assistant: t.assistant_text.clone(),
                tools: t
                    .tool_calls
                    .iter()
                    .map(|c| ToolDigest {
                        title: c.title.clone(),
                        ..ToolDigest::default()
                    })
                    .collect(),
            })
            .collect();
        let home = self.ctx.config.home.clone();
        let chars =
            tokio::task::spawn_blocking(move || crate::recall::Store::new(&home).config().handover)
                .await
                .unwrap_or(0);
        let history = if turns.is_empty() {
            "(no turns yet)".to_owned()
        } else {
            render_history(&turns, history_budget(chars))
        };
        let prompt = format!(
            "{INSTRUCTION}\n\n<harness-conversation kind=\"side-question\">\n{history}</harness-conversation>\n\nSide question: {question}"
        );
        self.ask_aside(&agent, &detail.summary.workspace_path, &prompt)
            .await
    }

    async fn ask_aside(&self, agent: &AgentId, cwd: &str, prompt: &str) -> ApiResult<String> {
        let connection = self
            .ctx
            .pool
            .acquire(agent, false)
            .await
            .map_err(ApiError::AgentUnavailable)?;
        let result = aside_turn(&connection, cwd, prompt).await;
        self.ctx.pool.release(agent, connection.generation()).await;
        result
    }
}

async fn aside_turn(connection: &Arc<AcpConnection>, cwd: &str, prompt: &str) -> ApiResult<String> {
    let created = connection
        .call("session/new", json!({"cwd": cwd, "mcpServers": []}))
        .await
        .map_err(|e| ApiError::AgentUnavailable(e.message))?;
    let native = created
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::Internal("session/new returned no sessionId".into()))?
        .to_owned();
    let answer = Arc::new(Mutex::new(String::new()));
    connection.register_route(&native, sink(Arc::downgrade(connection), answer.clone()));
    let params = json!({"sessionId": native, "prompt": [{"type": "text", "text": prompt}]});
    let outcome =
        tokio::time::timeout(ANSWER_WAIT, connection.call("session/prompt", params)).await;
    if outcome.is_err() {
        connection.notify("session/cancel", json!({"sessionId": native}));
    }
    connection.remove_route(&native);
    let text = answer
        .lock()
        .map(|a| a.trim().to_owned())
        .unwrap_or_default();
    match outcome {
        Ok(Ok(_)) if !text.is_empty() => Ok(text),
        Ok(Ok(_)) => Err(ApiError::Internal("the agent gave no answer".into())),
        Ok(Err(error)) => Err(ApiError::AgentUnavailable(error.message)),
        Err(_) => Err(ApiError::Busy("the side question timed out".into())),
    }
}

/// Collects the answer text; every tool permission is refused (a side question only reads the conversation).
fn sink(connection: Weak<AcpConnection>, answer: Arc<Mutex<String>>) -> RouteSink {
    Arc::new(move |inbound| match inbound {
        Inbound::Update { update, .. } => {
            let kind = update.get("sessionUpdate").and_then(Value::as_str);
            let text = update.pointer("/content/text").and_then(Value::as_str);
            if let (Some("agent_message_chunk"), Some(text)) = (kind, text) {
                if let Ok(mut answer) = answer.lock() {
                    answer.push_str(text);
                }
            }
        }
        Inbound::Request { id, method, .. } => {
            let Some(connection) = connection.upgrade() else {
                return;
            };
            if method == "session/request_permission" {
                connection.respond(&id, json!({"outcome": {"outcome": "cancelled"}}));
            } else {
                connection.respond_error(&id, -32601, "not available in a side question");
            }
        }
    })
}
