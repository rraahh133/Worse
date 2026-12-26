use super::*;

/// How long the end of a response may take after its last event.
const TAIL: Duration = Duration::from_secs(1);

/// Reads what is left of a response after `[DONE]`, so that its connection ends in order and is used again.
// 修复：收到 [DONE] 就丢掉响应，连接在结尾到达之前被切断：每次调用都要重新连接，
// 而且有的透明代理会把同一个请求再发一遍，服务商白白多算一次，也更快碰到限速。
pub(super) async fn read_to_end<T>(stream: &mut (impl futures_util::Stream<Item = T> + Unpin)) {
    let rest = async { while stream.next().await.is_some() {} };
    let _ = tokio::time::timeout(TAIL, rest).await;
}

/// Whether the provider will say no to the same request every time.
fn refused(error: &Value) -> bool {
    ["code", "type", "status"].iter().any(|key| {
        let text = match error.get(*key) {
            Some(Value::String(text)) => text.to_lowercase(),
            Some(Value::Number(number)) => number.to_string(),
            _ => return false,
        };
        matches!(text.as_str(), "400" | "401" | "403" | "404" | "413" | "422")
            || [
                "invalid",
                "context_length",
                "authentication",
                "permission",
                "not_found",
            ]
            .iter()
            .any(|word| text.contains(word))
    })
}

/// Adds a streamed `function.name` piece to the name so far.
// 修复：DeepSeek 等服务在每个分片里都重复完整的函数名，直接拼接得到 "run_commandrun_command…"，
// 工具找不到。重复的完整名或累计名直接覆盖，只有真正的片段才拼接。
pub(super) fn merge_name(name: &mut String, piece: &str) {
    if piece.starts_with(name.as_str()) {
        piece.clone_into(name);
    } else if !name.ends_with(piece) {
        name.push_str(piece);
    }
}

/// Accumulates streamed deltas into a [`Completion`] and forwards text to the client.
pub(super) struct Accumulator<'a> {
    pub(super) agent: &'a Agent,
    pub(super) session: &'a str,
    pub(super) out: Completion,
    pub(super) calls: Vec<(String, String, String)>,
}

impl Accumulator<'_> {
    pub(super) fn text(&mut self, kind: &str, text: &str) {
        if text.is_empty() {
            return;
        }
        if kind == "agent_message_chunk" {
            self.out.content.push_str(text);
        } else {
            self.out.reasoning.push_str(text);
        }
        self.agent.update(
            self.session,
            &json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}),
        );
    }

    pub(super) fn usage(&mut self, usage: Option<&Value>) {
        let Some(usage) = usage else { return };
        let n = |k: &str| usage.get(k).and_then(Value::as_u64).unwrap_or(0);
        self.out.input_tokens = self.out.input_tokens.max(n("prompt_tokens"));
        self.out.output_tokens = self.out.output_tokens.max(n("completion_tokens"));
        let (read, write) = cache_tokens(usage);
        self.out.cache_read_tokens = self.out.cache_read_tokens.max(read);
        self.out.cache_write_tokens = self.out.cache_write_tokens.max(write);
    }

    pub(super) fn tool_delta(&mut self, call: &Value) {
        let id = call.get("id").and_then(Value::as_str).unwrap_or_default();
        let index = match call.get("index").and_then(Value::as_u64) {
            Some(i) => usize::try_from(i).unwrap_or(usize::MAX),
            // 部分兼容服务不带 index：新 id 视为新调用，否则续写最后一个。
            None if !id.is_empty() && self.calls.last().map_or(true, |c| c.0 != id) => {
                self.calls.len()
            }
            None => self.calls.len().saturating_sub(1),
        };
        if index == usize::MAX {
            return;
        }
        while self.calls.len() <= index {
            self.calls
                .push((String::new(), String::new(), String::new()));
        }
        let slot = &mut self.calls[index];
        if !id.is_empty() {
            id.clone_into(&mut slot.0);
        }
        if let Some(f) = call.get("function") {
            if let Some(name) = f.get("name").and_then(Value::as_str) {
                merge_name(&mut slot.1, name);
            }
            if let Some(args) = f.get("arguments") {
                match args {
                    Value::String(s) => slot.2.push_str(s),
                    Value::Null => {}
                    other => slot.2.push_str(&other.to_string()),
                }
            }
        }
    }

    /// One parsed chunk (streamed) or the whole response (non-streamed).
    pub(super) fn chunk(&mut self, value: &Value) -> Result<(), Value> {
        if let Some(error) = value.get("error") {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .map_or_else(|| error.to_string(), str::to_owned);
            let mut out = json!({"code": -32603, "message": format!("{}: {}", self.agent.provider.label, preview(self.agent, &message))});
            // 修复：服务商先回 200、回答途中才报错时，错误没有任何分类，无人值守运行一次就放弃，之前做的全部白费。
            if !refused(error) {
                out["data"] = json!({ BROKE_OFF: true });
            }
            return Err(out);
        }
        self.usage(value.get("usage"));
        let Some(choice) = value.pointer("/choices/0") else {
            return Ok(());
        };
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.out.finish_reason = Some(reason.to_owned());
        }
        let delta = choice.get("delta").or_else(|| choice.get("message"));
        let Some(delta) = delta else { return Ok(()) };
        for key in ["reasoning_content", "reasoning"] {
            if let Some(text) = delta.get(key).and_then(Value::as_str) {
                self.text("agent_thought_chunk", text);
            }
        }
        if let Some(text) = delta.get("content").and_then(Value::as_str) {
            self.text("agent_message_chunk", text);
        }
        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for call in calls {
                self.tool_delta(call);
            }
        }
        Ok(())
    }

    /// The answer has done nothing but think, far beyond `max_tokens`.
    pub(super) fn thought_enough(&self) -> bool {
        self.calls.is_empty()
            && self.out.content.trim().is_empty()
            && self.agent.thought_enough(&self.out.reasoning)
    }

    /// Ends the answer here, as if the provider had cut it off.
    pub(super) fn stop(self) -> Completion {
        let mut out = self.finish();
        out.finish_reason = Some("length".into());
        out.stopped = true;
        out
    }

    pub(super) fn finish(mut self) -> Completion {
        for (i, (id, name, arguments)) in self.calls.into_iter().enumerate() {
            if name.is_empty() {
                continue;
            }
            self.out.tool_calls.push(ToolCall {
                id: if id.is_empty() {
                    format!("call_{i}_{}", now_secs())
                } else {
                    id
                },
                name,
                arguments,
            });
        }
        self.out
    }
}
