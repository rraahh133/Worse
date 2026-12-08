//! `/btw <question>`: a side question about the open conversation. The hub answers it in a throwaway agent
//! session (`HarnessCore::side_question`); the card above the composer shows it. The running turn, the queue
//! and the transcript are not touched.

use super::super::with_state;
use super::{sv, ChatCall, ChatUi, Command, ComponentHandle, SharedString, UiState};

/// The question of a composer text that is a `/btw` command (`Some("")` = the command without a question).
#[must_use]
pub(in crate::bridge) fn btw_question(text: &str) -> Option<&str> {
    let rest = text.trim_start().strip_prefix("/btw")?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

impl UiState {
    /// Sends a side question for the open session and shows the card while it is answered.
    pub(in crate::bridge) fn ask_btw(&mut self, question: &str) {
        {
            let dock = self.dock();
            dock.set_btw_shown(true);
            dock.set_btw_question(sv(question));
        }
        let Some(session) = self.active.clone() else {
            self.show_btw(Err("Open a conversation first: /btw asks about it.".into()));
            return;
        };
        if question.is_empty() {
            self.show_btw(Err("Usage: /btw <question>".into()));
            return;
        }
        self.dock_state.btw += 1;
        let number = self.dock_state.btw;
        let dock = self.dock();
        dock.set_btw_busy(true);
        dock.set_btw_failed(false);
        dock.set_btw_answer(SharedString::new());
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.send(Command::Chat(ChatCall::SideQuestion {
            session,
            question: question.to_owned(),
            reply,
        }));
        let _ = slint::spawn_local(async move {
            let result = match answer.await {
                Ok(result) => result.map_err(|e| e.to_string()),
                Err(_) => Err("Harness is shutting down".to_owned()),
            };
            with_state(|s| {
                if s.dock_state.btw == number {
                    s.show_btw(result);
                }
            });
        });
    }

    fn show_btw(&self, result: Result<String, String>) {
        let dock = self.dock();
        dock.set_btw_busy(false);
        dock.set_btw_failed(result.is_err());
        dock.set_btw_answer(sv(&result.unwrap_or_else(|e| e)));
    }

    pub(super) fn btw_action(&mut self, action: &str) {
        match action {
            "copy" => {
                let text = self.dock().get_btw_answer();
                self.window.global::<ChatUi>().invoke_copy(text);
            }
            "dismiss" => {
                // 关闭后迟到的回答不再弹出。
                self.dock_state.btw += 1;
                let dock = self.dock();
                dock.set_btw_shown(false);
                dock.set_btw_busy(false);
                dock.set_btw_answer(SharedString::new());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::btw_question;

    #[test]
    fn parses_btw_command() {
        assert_eq!(btw_question("/btw what is x?"), Some("what is x?"));
        assert_eq!(btw_question("  /btw\nmulti"), Some("multi"));
        assert_eq!(btw_question("/btw"), Some(""));
        assert_eq!(btw_question("/btwx"), None);
        assert_eq!(btw_question("hello /btw"), None);
    }
}
