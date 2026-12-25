//! Stops long thinking in a headless run. A few answers that think for many thousands of tokens (decoding bytes,
//! tracing code by hand) cost as much as all others together, and most of them end in the script that could have
//! come first.
//!
//! `max_tokens` cannot do it: some providers do not count thinking in it (an answer limited to 1,000 tokens thought
//! for 20,000). So the agent counts along and closes the stream. What was thought so far goes back to the model as
//! notes, and the next answer acts on them without thinking: where it was allowed to think, every third one went
//! through all of it again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::llm::Completion;

/// Thinking of one answer, in bytes: about 6,000 tokens.
const THINKING: usize = 20_000;
/// The `reasoning_effort` that switches thinking off.
const OFF: &str = "none";
/// Providers cache a prompt in blocks of up to this many tokens.
const BLOCK: u64 = 1024;

#[derive(Default)]
pub struct AnswerLimit {
    /// The last answer ended in its thinking: the next one acts on the notes and is not stopped itself.
    act: AtomicBool,
    /// The provider does not take [`OFF`].
    refused: AtomicBool,
    /// Prompt tokens and size of the last request whose usage is known.
    known: Mutex<(u64, usize)>,
}

impl AnswerLimit {
    /// Whether an answer that has only thought so far is stopped now.
    pub fn reached(&self, thinking: &str) -> bool {
        thinking.len() > THINKING && !self.act.load(Ordering::SeqCst)
    }

    /// The effort of the next request; `usual` is the provider's setting.
    pub fn effort<'a>(&self, usual: &'a str) -> &'a str {
        if self.act.load(Ordering::SeqCst) && !self.refused.load(Ordering::SeqCst) {
            OFF
        } else {
            usual
        }
    }

    /// The provider answered "bad request". True when that request was one without thinking, which not every
    /// provider knows: it is sent again with the usual effort, and so are all later ones.
    pub fn refuse(&self) -> bool {
        self.act.load(Ordering::SeqCst) && !self.refused.swap(true, Ordering::SeqCst)
    }

    /// An answer arrived whole.
    pub fn reset(&self) {
        self.act.store(false, Ordering::SeqCst);
    }

    /// The note for the model after an answer that ended in its thinking or inside a tool call. `None` when there
    /// is no thinking to keep, and for a cut text: that stays in the history as it is.
    pub fn cut(&self, answer: &Completion) -> Option<String> {
        let notes = answer.reasoning.trim();
        let call = answer.tool_calls.first();
        let keep = !notes.is_empty() && (call.is_some() || answer.content.trim().is_empty());
        self.act.store(keep && call.is_none(), Ordering::SeqCst);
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
                    "The answer reached the output limit inside the {} call and nothing of it ran. Do it in smaller \
                     steps, one part per call.",
                    call.name
                )
            },
        );
        Some(format!(
            "\n\n[Harness] Your notes on this so far:\n<notes>\n{notes}\n</notes>\n{next}"
        ))
    }

    /// Fills in what a stopped answer used: its stream was closed before the provider reported it. Estimated from
    /// the request before, `request` being the size of this one, and rather too high than too low, so that a run
    /// never looks cheaper than it was.
    pub fn measure(&self, answer: &mut Completion, request: usize) {
        let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if !answer.stopped {
            if answer.input_tokens > 0 {
                *known = (answer.input_tokens, request);
            }
            return;
        }
        if answer.output_tokens > 0 {
            return; // This provider reports the usage while it streams.
        }
        let (tokens, size) = *known;
        answer.output_tokens = count(answer.reasoning.len()) / 3;
        if size == 0 {
            answer.input_tokens = count(request) / 3;
            return;
        }
        answer.input_tokens = count(request).saturating_mul(tokens) / count(size);
        // A request smaller than the one before starts differently (its oldest messages were folded).
        if request >= size {
            answer.cache_read_tokens = tokens / BLOCK * BLOCK;
        }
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
    fn long_thinking_is_stopped_and_the_next_answer_acts_on_the_notes() {
        let limit = AnswerLimit::default();
        let long = "x".repeat(THINKING + 1);
        assert!(!limit.reached(&long[1..]));
        assert!(limit.reached(&long));
        assert_eq!(limit.effort("low"), "low");
        let note = limit
            .cut(&answer("the header has 100 bytes", None))
            .unwrap();
        assert!(note.contains("<notes>\nthe header has 100 bytes\n</notes>"));
        assert!(note.contains("small script"), "{note}");
        // The answer after a stop has no thinking, and is never stopped where the provider thinks anyway.
        assert_eq!(limit.effort("low"), OFF);
        assert!(!limit.reached(&long));
        limit.reset();
        assert_eq!(limit.effort("low"), "low");
        assert!(limit.reached(&long));
    }

    #[test]
    fn a_provider_that_always_thinks_gets_the_usual_effort() {
        let limit = AnswerLimit::default();
        assert!(
            !limit.refuse(),
            "a bad request that has nothing to do with it"
        );
        limit.cut(&answer("plan", None)).unwrap();
        assert!(limit.refuse());
        assert_eq!(limit.effort("low"), "low");
        assert!(!limit.refuse(), "sent again once, not forever");
        limit.reset();
        limit.cut(&answer("plan", None)).unwrap();
        assert_eq!(limit.effort(""), "");
    }

    #[test]
    fn a_cut_call_is_sent_in_smaller_steps_and_a_cut_text_stays_as_it_is() {
        let limit = AnswerLimit::default();
        let note = limit.cut(&answer("plan", Some("write_file"))).unwrap();
        assert!(note.contains("inside the write_file call"), "{note}");
        assert_eq!(limit.effort("low"), "low");
        // A provider that hides the thinking leaves no notes to act on.
        assert_eq!(limit.cut(&answer("", None)), None);
        assert_eq!(limit.effort("low"), "low");
        let mut text = answer("plan", None);
        text.content = "Done: ".into();
        assert_eq!(limit.cut(&text), None);
    }

    #[test]
    fn a_stopped_answer_is_measured_by_the_request_before() {
        let limit = AnswerLimit::default();
        let stopped = |request: usize| {
            let mut answer = answer(&"x".repeat(21_000), None);
            answer.stopped = true;
            limit.measure(&mut answer, request);
            (
                answer.input_tokens,
                answer.cache_read_tokens,
                answer.output_tokens,
            )
        };
        assert_eq!(stopped(30_000), (10_000, 0, 7_000));
        let mut whole = answer("", Some("read_file"));
        whole.input_tokens = 10_000;
        limit.measure(&mut whole, 40_000);
        assert_eq!(whole.input_tokens, 10_000);
        assert_eq!(stopped(44_000), (11_000, 9_216, 7_000));
        assert_eq!(stopped(20_000), (5_000, 0, 7_000));
        let mut reported = answer("x", None);
        (
            reported.stopped,
            reported.input_tokens,
            reported.output_tokens,
        ) = (true, 9, 8);
        limit.measure(&mut reported, 44_000);
        assert_eq!((reported.input_tokens, reported.output_tokens), (9, 8));
    }
}
