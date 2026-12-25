//! What a headless run does about an answer that ended in its thinking or inside a tool call: what was thought
//! goes back to the model as notes instead of being lost.
//!
//! The limit is `max_tokens`. Some providers do not count thinking in it (an answer limited to 1,000 tokens thought
//! for 20,000), so the agent counts along and closes the stream when that limit is far behind. A closed stream has
//! no usage report and its tokens are estimated, so this is only for such providers: where the limit holds, the
//! provider always ends the answer first.

use std::sync::{Mutex, PoisonError};

use super::output::line_start_after;
use crate::llm::Completion;

/// Bytes of one token at most: about 3 in English thinking, 5 in Chinese.
const TOKEN_BYTES: u64 = 6;
/// Thinking that goes back as notes, in bytes. Of longer thinking the end is kept: the conclusions are there.
const NOTES: usize = 20_000;
/// Providers cache a prompt in blocks of up to this many tokens.
const BLOCK: u64 = 1024;

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Whether an answer that has only thought so far went on after `max_tokens` (0 = no limit).
pub fn endless(thinking: &str, max_tokens: u64) -> bool {
    max_tokens > 0 && count(thinking.len()) / TOKEN_BYTES > max_tokens
}

/// The note for the model after an answer that ended in its thinking or inside a tool call. `None` when there is no
/// thinking to keep, and for a cut text: that stays in the history as it is.
pub fn cut_note(answer: &Completion) -> Option<String> {
    let thinking = answer.reasoning.trim();
    let call = answer.tool_calls.first();
    if thinking.is_empty() || (call.is_none() && !answer.content.trim().is_empty()) {
        return None;
    }
    let notes = match thinking.len().checked_sub(NOTES) {
        None | Some(0) => thinking.to_owned(),
        Some(more) => format!("[...]\n{}", &thinking[line_start_after(thinking, more)..]),
    };
    let next = call.map_or_else(
        || {
            "That was long enough. Do not go through it again: in this answer run the small script that settles \
             the open question, or write the file with what you know."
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

/// Prompt tokens and size of the last request whose usage is known.
#[derive(Default)]
pub struct LastRequest(Mutex<(u64, usize)>);

impl LastRequest {
    /// Fills in what a closed answer used. Estimated from the request before, `request` being the size of this one,
    /// and rather too high than too low, so that a run never looks cheaper than it was.
    pub fn measure(&self, answer: &mut Completion, request: usize) {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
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
    fn a_stream_is_closed_only_far_beyond_the_limit() {
        // The most a provider that keeps to 1,000 tokens can send: Chinese, two characters per token.
        assert!(!endless(&"想".repeat(2_000), 1_000));
        assert!(endless(&"think ".repeat(1_001), 1_000));
        assert!(!endless(&"think ".repeat(100_000), 0), "no limit is set");
    }

    #[test]
    fn thinking_goes_back_as_notes_and_a_cut_text_stays_as_it_is() {
        let note = cut_note(&answer("the header has 100 bytes", None)).unwrap();
        assert!(note.contains("<notes>\nthe header has 100 bytes\n</notes>"));
        assert!(note.contains("small script"), "{note}");
        let note = cut_note(&answer("plan", Some("write_file"))).unwrap();
        assert!(note.contains("inside the write_file call"), "{note}");
        // A provider that hides the thinking leaves nothing to keep.
        assert_eq!(cut_note(&answer("", None)), None);
        assert_eq!(cut_note(&answer("", Some("write_file"))), None);
        let mut text = answer("plan", None);
        text.content = "Done: ".into();
        assert_eq!(cut_note(&text), None);
    }

    #[test]
    fn of_very_long_thinking_the_end_is_kept() {
        let long = "über den Kopf nachdenken\n".repeat(4_000) + "so it is 42";
        let note = cut_note(&answer(&long, None)).unwrap();
        assert!(note.len() < NOTES + 500, "{}", note.len());
        assert!(
            note.contains("<notes>\n[...]\nüber den Kopf")
                && note.contains("so it is 42\n</notes>"),
            "{note}"
        );
    }

    #[test]
    fn a_closed_answer_is_measured_by_the_request_before() {
        let last = LastRequest::default();
        let closed = |request: usize| {
            let mut answer = answer(&"x".repeat(21_000), None);
            answer.stopped = true;
            last.measure(&mut answer, request);
            (
                answer.input_tokens,
                answer.cache_read_tokens,
                answer.output_tokens,
            )
        };
        assert_eq!(closed(30_000), (10_000, 0, 7_000));
        let mut whole = answer("", Some("read_file"));
        whole.input_tokens = 10_000;
        last.measure(&mut whole, 40_000);
        assert_eq!(whole.input_tokens, 10_000);
        assert_eq!(closed(44_000), (11_000, 9_216, 7_000));
        assert_eq!(closed(20_000), (5_000, 0, 7_000));
        let mut reported = answer("x", None);
        (
            reported.stopped,
            reported.input_tokens,
            reported.output_tokens,
        ) = (true, 9, 8);
        last.measure(&mut reported, 44_000);
        assert_eq!((reported.input_tokens, reported.output_tokens), (9, 8));
    }
}
