//! The steps of a headless run as an ATIF v1 file (<https://atif.harborframework.com>), rewritten after every
//! model call so that a run stopped by a time limit still leaves its steps.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use serde_json::{json, Value};

use crate::compress::role;
use crate::llm::{content_text, Completion};
use crate::Provider;

const SCHEMA: &str = "ATIF-v1.8";

#[derive(Default, Clone, Copy)]
struct Usage {
    calls: u64,
    input: u64,
    output: u64,
    cached: u64,
    /// Calls the agent stopped: the provider never reported their tokens, so those are estimated.
    stopped: u64,
}

impl Usage {
    fn add(&mut self, c: &Completion) {
        self.calls += 1;
        self.input += c.input_tokens;
        self.output += c.output_tokens;
        self.cached += c.cache_read_tokens;
        self.stopped += u64::from(c.stopped);
    }

    /// Says in `metrics` how many of its calls are estimated.
    fn mark(self, metrics: &mut Value) {
        if self.stopped > 0 {
            metrics["extra"] = json!({"calls_with_estimated_usage": self.stopped});
        }
    }
}

#[derive(Default)]
struct State {
    /// Absolute ref of the next message to record (`Folds::base` + index).
    next: u64,
    steps: Vec<Value>,
    tools: Vec<Value>,
    /// Model calls since the last recorded answer (one, or more when an answer was empty or cut off).
    pending: Usage,
    reasoning: String,
    /// When the last model call ended.
    answered: String,
    total: Usage,
}

pub struct Recorder {
    path: PathBuf,
    state: Mutex<State>,
}

impl Recorder {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            state: Mutex::default(),
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The system prompt and the tools, once at the start.
    pub fn start(&self, system: &str, tools: &[Value]) {
        self.with(|s| {
            if s.steps.is_empty() {
                s.steps
                    .push(json!({"step_id": 1, "source": "system", "message": system}));
                s.tools = tools.to_vec();
            }
        });
    }

    /// One finished model call.
    pub fn call(&self, completion: &Completion) {
        self.with(|s| {
            s.pending.add(completion);
            s.total.add(completion);
            // An answer that was cut off is followed by another one: the step keeps the thinking of both.
            if !s.reasoning.is_empty() {
                s.reasoning.push_str("\n\n");
            }
            s.reasoning.push_str(&completion.reasoning);
            s.answered = now();
        });
    }

    /// Records the messages not seen yet; `base` is the absolute ref of `messages[0]`.
    pub fn messages(&self, base: u64, messages: &[Value]) {
        self.with(|s| {
            let skip = usize::try_from(s.next.saturating_sub(base)).unwrap_or(usize::MAX);
            for message in messages.iter().skip(skip) {
                s.add(message);
            }
            s.next = base + u64::try_from(messages.len()).unwrap_or(0);
        });
    }

    pub fn save(&self, provider: &Provider) {
        let body = self.with(|s| s.document(provider)).to_string();
        let tmp = self.path.with_extension("json.tmp");
        let saved = std::fs::write(&tmp, body).and_then(|()| std::fs::rename(&tmp, &self.path));
        if let Err(error) = saved {
            eprintln!("cannot write {}: {error}", self.path.display());
        }
    }
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

impl State {
    fn add(&mut self, message: &Value) {
        let text = content_text(message.get("content")).unwrap_or_default();
        match role(message) {
            "assistant" => {
                let step = self.answer(message, &text);
                self.steps.push(step);
            }
            "tool" => {
                let last = self.steps.iter_mut().rfind(|s| s["source"] == "agent");
                if let Some(step) = last {
                    let result =
                        json!({"source_call_id": message["tool_call_id"], "content": text});
                    match step.pointer_mut("/observation/results") {
                        Some(Value::Array(results)) => results.push(result),
                        _ => step["observation"] = json!({"results": [result]}),
                    }
                }
            }
            _ => {
                let id = self.steps.len() + 1;
                self.steps.push(
                    json!({"step_id": id, "source": "user", "timestamp": now(), "message": text}),
                );
            }
        }
    }

    fn answer(&mut self, message: &Value, text: &str) -> Value {
        let usage = std::mem::take(&mut self.pending);
        let mut step = json!({
            "step_id": self.steps.len() + 1,
            "source": "agent",
            "timestamp": self.answered,
            "message": text,
            "llm_call_count": usage.calls,
            "metrics": {
                "prompt_tokens": usage.input,
                "completion_tokens": usage.output,
                "cached_tokens": usage.cached
            }
        });
        usage.mark(&mut step["metrics"]);
        let reasoning = std::mem::take(&mut self.reasoning);
        if !reasoning.is_empty() {
            step["reasoning_content"] = json!(reasoning);
        }
        let calls: Vec<Value> = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|call| {
                let raw = call["function"]["arguments"].as_str().unwrap_or("{}");
                let arguments = serde_json::from_str::<Value>(raw)
                    .ok()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({"raw": raw}));
                json!({"tool_call_id": call["id"], "function_name": call["function"]["name"], "arguments": arguments})
            })
            .collect();
        if !calls.is_empty() {
            step["tool_calls"] = json!(calls);
        }
        step
    }

    fn document(&self, provider: &Provider) -> Value {
        let mut document = json!({
            "schema_version": SCHEMA,
            "agent": {
                "name": "worse-harness",
                "version": env!("CARGO_PKG_VERSION"),
                "model_name": provider.model,
                "tool_definitions": self.tools
            },
            "steps": self.steps,
            "final_metrics": {
                "total_prompt_tokens": self.total.input,
                "total_completion_tokens": self.total.output,
                "total_cached_tokens": self.total.cached,
                "total_steps": self.steps.len()
            }
        });
        self.total.mark(&mut document["final_metrics"]);
        document
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(input: u64) -> Completion {
        Completion {
            reasoning: "why".into(),
            input_tokens: input,
            output_tokens: 5,
            ..Completion::default()
        }
    }

    #[test]
    fn messages_become_numbered_steps_with_their_results() {
        let r = Recorder::new(PathBuf::from("unused"));
        r.start("be brief", &[json!({"type": "function"})]);
        let mut messages = vec![json!({"role": "user", "content": "fix it"})];
        r.messages(0, &messages);
        r.call(&call(10));
        r.call(&call(20));
        messages.push(json!({"role": "assistant", "content": "", "tool_calls": [
            {"id": "a", "function": {"name": "read_file", "arguments": "{\"path\":\"x\"}"}},
            {"id": "b", "function": {"name": "run_command", "arguments": "not json"}}
        ]}));
        messages.push(json!({"role": "tool", "tool_call_id": "a", "content": "one"}));
        messages.push(json!({"role": "tool", "tool_call_id": "b", "content": "two"}));
        r.messages(0, &messages);
        // The oldest message was dropped from the history: nothing is recorded twice.
        messages.remove(0);
        messages.push(json!({"role": "assistant", "content": "done"}));
        r.call(&call(30));
        r.messages(1, &messages);
        r.with(|s| {
            let sources: Vec<_> = s.steps.iter().map(|x| x["source"].clone()).collect();
            assert_eq!(sources, ["system", "user", "agent", "agent"]);
            let step = &s.steps[2];
            assert_eq!(step["step_id"], 3);
            assert_eq!(step["llm_call_count"], 2);
            assert_eq!(step["metrics"]["prompt_tokens"], 30);
            assert_eq!(step["tool_calls"][0]["arguments"]["path"], "x");
            assert_eq!(step["tool_calls"][1]["arguments"]["raw"], "not json");
            assert_eq!(step["observation"]["results"][1]["content"], "two");
            assert_eq!(s.steps[3]["message"], "done");
            assert_eq!(s.steps[3]["reasoning_content"], "why");
            assert!(s.steps[3]["timestamp"]
                .as_str()
                .is_some_and(|t| t.ends_with('Z')));
            assert_eq!(s.total.input, 60);
        });
    }
}
