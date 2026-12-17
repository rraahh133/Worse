//! Live work of a web AI app (`ChatGPT`, `Gemini`) in this chat (API 0.34.0). The first call opens a running
//! turn ("`ChatGPT` is working in this chat"); each call shows up in progress, then finished; the turn ends when
//! the web app goes quiet (`tool: None` from `harness-remote`) or the user sends a message here. The finished
//! turn is part of the next agent's catch-up like any other.

use harness_core_api::{
    AgentId, ApiError, ApiResult, EventKind, ExternalSay, ExternalToolCall, ThoughtView,
    ToolCallStatus, ToolCallView, TurnId, TurnOutcome, TurnStatus, TurnView,
};
use serde_json::{json, Value};

use super::SessionActor;
use crate::store;
use crate::util::{new_id, now_ms};

/// Agent id of web AI turns (shown as the id when no agent of that name exists).
const AGENT: &str = "web-ai";
const STOP: &str = "external";

fn user_text(source: &str) -> String {
    format!("{source} is working in this chat through Harness (web AI app)")
}

fn agent() -> AgentId {
    AgentId::new(AGENT)
}

impl SessionActor {
    /// Index of the running web turn (always the last turn while it runs).
    fn live_external(&self) -> Option<usize> {
        let last = self.turns.len().checked_sub(1)?;
        let turn = &self.turns[last];
        (turn.agent.as_ref() == Some(&agent()) && turn.status == TurnStatus::Running)
            .then_some(last)
    }

    pub(super) async fn on_record_external(&mut self, call: ExternalToolCall) -> ApiResult<()> {
        if call.tool.is_none() && call.say.is_none() {
            self.close_external().await;
            return Ok(());
        }
        // 网页里用户的新消息：结束上一回合，以这条消息开一个新回合。
        let prompt = match &call.say {
            Some(ExternalSay::Prompt(text)) => Some(text.clone()),
            _ => None,
        };
        let index = match (self.live_external(), prompt) {
            (Some(index), None) => index,
            (live, prompt) => {
                if live.is_some() {
                    self.close_external().await;
                }
                // 聊天里的 agent 正在跑回合时不插入网页回合（序号和队列会错乱）。
                if self.busy() {
                    return Err(ApiError::Busy("the chat is running a turn".into()));
                }
                let text = prompt.unwrap_or_else(|| user_text(&call.source));
                self.open_external_turn(text).await?;
                self.turns.len() - 1
            }
        };
        match call.say {
            Some(ExternalSay::Thought(text)) => self.external_thought(index, text).await,
            Some(ExternalSay::Answer(text)) => self.external_answer(index, text).await,
            Some(ExternalSay::Prompt(_)) | None => {}
        }
        if let Some(tool) = call.tool {
            self.show_external_tool(index, tool).await;
        }
        Ok(())
    }

    async fn external_thought(&mut self, index: usize, text: String) {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let turn = &mut self.turns[index];
        let thought = ThoughtView {
            attempt: 1,
            text_offset: turn.assistant_text.len(),
            text: text.clone(),
        };
        turn.thoughts.push(thought.clone());
        let turn_id = turn.id.clone();
        let payload = serde_json::to_value(&thought).unwrap_or(Value::Null);
        self.append_event(&turn_id, "thought", payload).await;
        self.emit(EventKind::ThoughtDelta {
            turn_id,
            agent: agent(),
            text,
        });
    }

    async fn external_answer(&mut self, index: usize, text: String) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let turn = &mut self.turns[index];
        let piece = if turn.assistant_text.is_empty() {
            text.to_owned()
        } else {
            format!("\n\n{text}")
        };
        turn.assistant_text.push_str(&piece);
        let (turn_id, stored) = (turn.id.clone(), turn.clone());
        self.log_store(
            self.ctx
                .store
                .run(move |c| store::update_turn(c, &stored))
                .await,
        );
        self.emit(EventKind::MessageDelta {
            turn_id,
            agent: agent(),
            text: piece,
        });
    }

    async fn show_external_tool(&mut self, index: usize, tool: ToolCallView) {
        let turn = &mut self.turns[index];
        let new = !turn
            .tool_calls
            .iter()
            .any(|t| t.tool_call_id == tool.tool_call_id);
        store::merge_tool(&mut turn.tool_calls, tool.clone());
        let (turn_id, offset) = (turn.id.clone(), turn.assistant_text.len());
        let mut payload = serde_json::to_value(&tool).unwrap_or(Value::Null);
        if let (true, Some(object)) = (new, payload.as_object_mut()) {
            object.insert("attempt".into(), json!(1));
            object.insert("textOffset".into(), json!(offset));
        }
        self.append_event(&turn_id, "tool_call", payload).await;
        let (turn_id, agent) = (turn_id, agent());
        self.emit(if new {
            EventKind::ToolCall {
                turn_id,
                agent,
                tool,
            }
        } else {
            EventKind::ToolCallUpdated {
                turn_id,
                agent,
                tool,
            }
        });
        self.touch().await;
    }

    /// Ends the running web turn, if any (quiet web app, or the user takes over the chat).
    pub(super) async fn close_external(&mut self) {
        let Some(index) = self.live_external() else {
            return;
        };
        let turn = &mut self.turns[index];
        turn.status = TurnStatus::Completed;
        turn.stop_reason = Some(STOP.into());
        turn.finished_at = Some(now_ms());
        for tool in &mut turn.tool_calls {
            // 网页端没等到结果的调用（超时/断开）不能一直显示为进行中。
            if matches!(
                tool.status,
                Some(ToolCallStatus::InProgress | ToolCallStatus::Pending)
            ) {
                tool.status = Some(ToolCallStatus::Completed);
            }
        }
        let (turn_id, stored) = (turn.id.clone(), turn.clone());
        self.log_store(
            self.ctx
                .store
                .run(move |c| store::update_turn(c, &stored))
                .await,
        );
        self.emit(EventKind::TurnFinished {
            turn_id,
            agent: Some(agent()),
            outcome: TurnOutcome::Completed {
                stop_reason: STOP.into(),
            },
        });
    }

    async fn open_external_turn(&mut self, text: String) -> ApiResult<()> {
        let now = now_ms();
        let turn = TurnView {
            id: TurnId::new(new_id("turn")),
            seq: self.turns.last().map_or(1, |t| t.seq + 1),
            user_text: text,
            agent: Some(agent()),
            assistant_text: String::new(),
            status: TurnStatus::Running,
            stop_reason: None,
            error: None,
            attempts: Vec::new(),
            tool_calls: Vec::new(),
            permissions: Vec::new(),
            created_at: now,
            finished_at: None,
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
            agent: agent(),
            attempt: 1,
        });
        self.turns.push(turn);
        Ok(())
    }
}
