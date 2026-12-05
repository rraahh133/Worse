//! Steering (`_session/steering`): a message the client sends while a turn runs joins that turn as a user
//! message before the next model request, instead of waiting for the turn to end. The hub sends it for the
//! composer's Steer button and for a parent's `subagent_message` to a running subagent.
//!
//! An inbox exists only while a turn can still take messages: it is opened when the turn starts and closed
//! atomically when the model answers without tools and nothing is waiting, so a message is either injected
//! or refused (the hub then queues it), never lost.

use super::{json, session, text_param, Agent, Value};

impl Agent {
    /// Opens the inbox of `session` for its turn.
    pub(crate) fn open_steers(&self, session: &str) {
        if let Ok(mut map) = self.steers.lock() {
            map.entry(session.to_owned()).or_default();
        }
    }

    /// Drops the inbox when the turn ends early (error, cancel).
    pub(crate) fn close_steers(&self, session: &str) {
        if let Ok(mut map) = self.steers.lock() {
            map.remove(session);
        }
    }

    /// The messages that arrived since the last call; the inbox stays open.
    pub(crate) fn take_steers(&self, session: &str) -> Vec<Value> {
        self.steers
            .lock()
            .ok()
            .and_then(|mut map| map.get_mut(session).map(std::mem::take))
            .unwrap_or_default()
    }

    /// The turn would end: waiting messages, or close the inbox when there are none.
    pub(crate) fn take_steers_or_close(&self, session: &str) -> Vec<Value> {
        let Ok(mut map) = self.steers.lock() else {
            return Vec::new();
        };
        let waiting = map.get_mut(session).map(std::mem::take).unwrap_or_default();
        if waiting.is_empty() {
            map.remove(session);
        }
        waiting
    }

    /// `_session/steering`: `injected` when a turn of the session takes the message, else `idle`.
    pub(super) fn steer(&self, params: &Value) -> Value {
        let id = text_param(params, "sessionId");
        let content = session::prompt_content(params.get("prompt"));
        let injected = self
            .steers
            .lock()
            .is_ok_and(|mut map| map.get_mut(&id).map(|inbox| inbox.push(content)).is_some());
        json!({"outcome": if injected { "injected" } else { "idle" }})
    }
}

/// User messages for steered `contents`.
pub(crate) fn messages(contents: Vec<Value>) -> impl Iterator<Item = Value> {
    contents
        .into_iter()
        .map(|content| json!({"role": "user", "content": content}))
}
