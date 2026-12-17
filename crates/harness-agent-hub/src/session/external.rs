//! Tool calls of a web AI app (`ChatGPT`, `Gemini`) recorded in this chat (API 0.34.0). They become one finished
//! turn per stretch of web work, so the transcript shows them and the next agent gets them in its catch-up.

use harness_core_api::{
    AgentId, ApiError, ApiResult, EventKind, ExternalToolCall, ToolCallStatus, TurnId, TurnOutcome,
    TurnStatus, TurnView,
};
use serde_json::{json, Value};

use super::SessionActor;
use crate::store;
use crate::util::{new_id, now_ms};

/// Agent id of web AI turns (shown as the id when no agent of that name exists).
const AGENT: &str = "web-ai";
const STOP: &str = "external";
/// A call within this long of the previous one joins its turn.
const JOIN_MS: i64 = 15 * 60 * 1000;

fn user_text(source: &str) -> String {
    format!("{source} worked in this chat through Harness (web AI app)")
}

impl SessionActor {
    pub(super) async fn on_record_external(&mut self, call: ExternalToolCall) -> ApiResult<()> {
        // 正在运行/排队的回合不能插入外部回合（序号和队列会错乱），网页 AI 的记录直接跳过。
        if self.running.is_some()
            || self.paused.is_some()
            || self.steering.is_some()
            || !self.queue.is_empty()
        {
            return Err(ApiError::Busy("the chat is running a turn".into()));
        }
        let agent = AgentId::new(AGENT);
        let text = user_text(&call.source);
        let now = now_ms();
        let joins = self.turns.last().is_some_and(|t| {
            t.agent.as_ref() == Some(&agent)
                && t.stop_reason.as_deref() == Some(STOP)
                && t.user_text == text
                && now.saturating_sub(t.finished_at.unwrap_or(t.created_at)) < JOIN_MS
        });
        if !joins {
            self.open_external_turn(&agent, text, now).await?;
        }
        let Some(turn) = self.turns.last_mut() else {
            return Err(ApiError::Internal("no turn".into()));
        };
        let mut tool = call.tool;
        tool.status.get_or_insert(ToolCallStatus::Completed);
        if turn
            .tool_calls
            .iter()
            .any(|t| t.tool_call_id == tool.tool_call_id)
        {
            tool.tool_call_id = new_id("web");
        }
        store::merge_tool(&mut turn.tool_calls, tool.clone());
        turn.finished_at = Some(now);
        let (turn_id, stored) = (turn.id.clone(), turn.clone());
        self.ctx
            .store
            .run(move |c| store::update_turn(c, &stored))
            .await?;
        let mut payload = serde_json::to_value(&tool).unwrap_or(Value::Null);
        if let Some(object) = payload.as_object_mut() {
            object.insert("attempt".into(), json!(1));
            object.insert("textOffset".into(), json!(0));
        }
        self.append_event(&turn_id, "tool_call", payload).await;
        self.emit(EventKind::ToolCall {
            turn_id: turn_id.clone(),
            agent: agent.clone(),
            tool,
        });
        if !joins {
            self.emit(EventKind::TurnFinished {
                turn_id,
                agent: Some(agent),
                outcome: TurnOutcome::Completed {
                    stop_reason: STOP.into(),
                },
            });
        }
        self.touch().await;
        Ok(())
    }

    async fn open_external_turn(
        &mut self,
        agent: &AgentId,
        text: String,
        now: i64,
    ) -> ApiResult<()> {
        let turn = TurnView {
            id: TurnId::new(new_id("turn")),
            seq: self.turns.last().map_or(1, |t| t.seq + 1),
            user_text: text,
            agent: Some(agent.clone()),
            assistant_text: String::new(),
            status: TurnStatus::Completed,
            stop_reason: Some(STOP.into()),
            error: None,
            attempts: Vec::new(),
            tool_calls: Vec::new(),
            permissions: Vec::new(),
            created_at: now,
            finished_at: Some(now),
            segments: Vec::new(),
            context: Vec::new(),
            plan: Vec::new(),
            usage: None,
            context_usage: None,
            origin: None,
            thoughts: Vec::new(),
        };
        let (session, stored) = (self.row.id.clone(), turn.clone());
        self.ctx
            .store
            .run(move |c| {
                store::insert_turn(c, &session, &stored, None)?;
                store::update_turn(c, &stored)
            })
            .await?;
        self.emit(EventKind::TurnQueued {
            turn_id: turn.id.clone(),
            seq: turn.seq,
            user_text: turn.user_text.clone(),
            position: 0,
            background: false,
            images: Vec::new(),
        });
        self.emit(EventKind::TurnStarted {
            turn_id: turn.id.clone(),
            agent: agent.clone(),
            attempt: 1,
        });
        self.turns.push(turn);
        Ok(())
    }
}
