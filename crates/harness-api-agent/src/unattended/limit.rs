//! Stops long thinking in a headless run. A few answers that think for many thousands of tokens (decoding bytes,
//! tracing code by hand) cost as much as all others together, and most of them end in the script that could have
//! come first. The answer is cut by `max_tokens`, so the provider still reports what it used; what was thought so
//! far goes back to the model as notes, and nothing has to be worked out twice.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::llm::Completion;

/// Tokens of one answer, thinking and tool arguments together.
const ANSWER: u64 = 8_000;

#[derive(Default)]
pub struct AnswerLimit {
    /// The next answer may use all the provider allows: the last one was cut while it wrote a file or a text.
    full: AtomicBool,
}

impl AnswerLimit {
    /// `max_tokens` of the next request; `most` is the provider's own limit (0 = none known).
    pub fn tokens(&self, most: u64) -> u64 {
        if self.full.load(Ordering::SeqCst) || (1..ANSWER).contains(&most) {
            most
        } else {
            ANSWER
        }
    }

    /// An answer arrived whole.
    pub fn reset(&self) {
        self.full.store(false, Ordering::SeqCst);
    }

    /// The note for the model after an answer that was cut off while it thought or wrote a tool call. `None` for
    /// a cut text (it stays in the history as it is) and when there is no thinking to keep.
    pub fn cut(&self, answer: &Completion) -> Option<String> {
        let call = answer.tool_calls.first();
        let text = answer.content.trim();
        let notes = answer.reasoning.trim();
        let keep = !notes.is_empty() && (call.is_some() || text.is_empty());
        self.full.store(call.is_some() || !keep, Ordering::SeqCst);
        if !keep {
            return None;
        }
        let next = call.map_or_else(
            || {
                "That was long enough. Do not go through it again: in this answer run the small script that \
                 settles the open question, or write the file with what you know."
                    .to_owned()
            },
            |call| {
                format!(
                    "The answer was cut off inside the {} call and nothing of it ran. Send it again now.",
                    call.name
                )
            },
        );
        Some(format!(
            "\n\n[Harness] Your notes on this so far:\n<notes>\n{notes}\n</notes>\n{next}"
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::llm::ToolCall;

    fn answer(reasoning: &str, call: Option<&str>) -> Completion {
        Completion {
            reasoning: reasoning.into(),
            tool_calls: call
                .map(|name| ToolCall {
                    id: "1".into(),
                    name: name.into(),
                    arguments: "{\"path\": \"/a".into(),
                })
                .into_iter()
                .collect(),
            ..Completion::default()
        }
    }

    #[test]
    fn long_thinking_comes_back_as_notes_and_stays_limited() {
        let limit = AnswerLimit::default();
        assert_eq!(limit.tokens(32_768), ANSWER);
        assert_eq!(limit.tokens(0), ANSWER);
        assert_eq!(limit.tokens(4_096), 4_096);
        let note = limit
            .cut(&answer("the header has 100 bytes", None))
            .unwrap();
        assert!(note.contains("<notes>\nthe header has 100 bytes\n</notes>"));
        assert!(note.contains("small script"), "{note}");
        assert_eq!(limit.tokens(32_768), ANSWER);
    }

    #[test]
    fn a_cut_call_may_use_everything_until_an_answer_is_whole() {
        let limit = AnswerLimit::default();
        let note = limit.cut(&answer("plan", Some("write_file"))).unwrap();
        assert!(note.contains("write_file"), "{note}");
        assert_eq!(limit.tokens(32_768), 32_768);
        limit.reset();
        assert_eq!(limit.tokens(32_768), ANSWER);
        // A provider that hides the thinking: there are no notes to keep, so the next answer gets all the room.
        assert_eq!(limit.cut(&answer("", None)), None);
        assert_eq!(limit.tokens(32_768), 32_768);
        // A long text is kept by the turn loop itself.
        let mut text = answer("plan", None);
        text.content = "Done: ".into();
        assert_eq!(limit.cut(&text), None);
    }
}
