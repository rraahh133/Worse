//! RPC methods added for the phone redesign (API 0.33.0): list badges, agent option lists before a session
//! exists, steer / retry, unread marks, the Orchestra graph and subagent control.

use harness_core_api::{
    AgentId, HarnessCore, Orchestra, Retry, SendMessage, SessionId, TurnId, MAX_ORCHESTRA_NODES,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{fill, out, strict};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentOnly {
    agent: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Unread {
    #[serde(alias = "session_id")]
    session_id: String,
    unread: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RetryTurn {
    #[serde(alias = "session_id")]
    session_id: String,
    #[serde(alias = "turn_id")]
    turn_id: String,
    #[serde(default)]
    agent: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChildRef {
    #[serde(alias = "session_id")]
    session_id: String,
    #[serde(alias = "parent_id")]
    parent_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChildMessage {
    #[serde(alias = "session_id")]
    session_id: String,
    #[serde(alias = "parent_id")]
    parent_id: String,
    text: String,
}

/// `None` when `method` is not one of the methods in this module.
pub(super) async fn call(
    core: &dyn HarnessCore,
    method: &str,
    params: Value,
) -> Option<Result<Value, String>> {
    Some(match method {
        "session_activity" => out(core.session_activity().await),
        "agent_options" => match strict::<AgentOnly>(params) {
            Ok(request) if !request.agent.trim().is_empty() => out(core
                .agent_options(AgentId::from(request.agent.trim()))
                .await),
            Ok(_) => Err("invalid params: agent is required".to_owned()),
            Err(error) => Err(error),
        },
        "steer" => steer(core, params).await,
        "retry_turn" => retry(core, params).await,
        "set_unread" => match strict::<Unread>(params) {
            Ok(request) => out(core
                .set_unread(SessionId::from(request.session_id.as_str()), request.unread)
                .await),
            Err(error) => Err(error),
        },
        "get_orchestra" => out(core.get_orchestra().await),
        "set_orchestra" => set_orchestra(core, params).await,
        "stop_subagent" => stop_subagent(core, params).await,
        "message_subagent" => message_subagent(core, params).await,
        _ => return None,
    })
}

async fn steer(core: &dyn HarnessCore, params: Value) -> Result<Value, String> {
    let filled = fill(
        params,
        json!({ "agent": Value::Null, "clientMessageId": Value::Null, "context": [] }),
    );
    let request: SendMessage = strict(filled)?;
    if request.text.trim().is_empty() {
        return Err("invalid params: text is empty".to_owned());
    }
    out(core.steer(request).await)
}

async fn retry(core: &dyn HarnessCore, params: Value) -> Result<Value, String> {
    let request: RetryTurn = strict(params)?;
    let agent = request
        .agent
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty())
        .map(|id| AgentId::from(id.as_str()));
    // 手机端重试从不回滚文件：撤销文件改动只在桌面端确认后进行。
    out(core
        .retry_turn(Retry {
            session_id: SessionId::from(request.session_id.as_str()),
            turn_id: TurnId::from(request.turn_id.as_str()),
            agent,
            restore_files: false,
        })
        .await)
}

async fn set_orchestra(core: &dyn HarnessCore, params: Value) -> Result<Value, String> {
    let graph: Orchestra = strict(params)?;
    if graph.nodes.len() > MAX_ORCHESTRA_NODES {
        return Err(format!("at most {MAX_ORCHESTRA_NODES} agents"));
    }
    graph.validate()?;
    let known = core
        .list_agents()
        .await
        .map_err(|error| error.to_string())?;
    if let Some(node) = graph
        .nodes
        .iter()
        .find(|node| !known.iter().any(|agent| agent.id == node.agent))
    {
        return Err(format!("unknown agent: {}", node.agent));
    }
    out(core.set_orchestra(graph).await)
}

/// The child must really be a subagent of `parentId`, so a phone cannot address arbitrary sessions through
/// the subagent methods.
async fn own_child(core: &dyn HarnessCore, child: &str, parent: &str) -> Result<SessionId, String> {
    let id = SessionId::from(child);
    let detail = core
        .open_session(id.clone())
        .await
        .map_err(|error| error.to_string())?;
    if detail.summary.parent_id.as_ref().map(SessionId::as_str) != Some(parent) {
        return Err("not a subagent of this session".to_owned());
    }
    Ok(id)
}

async fn stop_subagent(core: &dyn HarnessCore, params: Value) -> Result<Value, String> {
    let request: ChildRef = strict(params)?;
    let id = own_child(core, &request.session_id, &request.parent_id).await?;
    out(core.stop(id).await)
}

/// Steers a running subagent, otherwise queues the message as its next turn.
async fn message_subagent(core: &dyn HarnessCore, params: Value) -> Result<Value, String> {
    let request: ChildMessage = strict(params)?;
    let text = request.text.trim().to_owned();
    if text.is_empty() {
        return Err("invalid params: text is empty".to_owned());
    }
    let id = own_child(core, &request.session_id, &request.parent_id).await?;
    let message = SendMessage {
        session_id: id,
        text,
        agent: None,
        client_message_id: None,
        context: Vec::new(),
    };
    match core.steer(message.clone()).await {
        Ok(accepted) => out(Ok(accepted)),
        Err(_) => out(core.send_message(message).await),
    }
}
