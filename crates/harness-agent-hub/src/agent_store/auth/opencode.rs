//! `OpenCode` extras for the sign-in card: which providers it is signed in to (`opencode auth list`, names only,
//! never `auth export`) and console methods to add, switch or sign out of accounts. `OpenCode`'s own ACP method
//! (`opencode acp --login`) stays the first choice; without any login it runs only its free models.

use std::path::Path;
use std::time::Duration;

use harness_core_api::AuthMethod;

use super::super::installed::Record;
use super::Method;

const LIST_TIMEOUT: Duration = Duration::from_secs(20);
/// Longest status text kept.
const STATUS_CAP: usize = 800;

pub(super) fn is_opencode(record: &Record) -> bool {
    let stem = Path::new(&record.program)
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase());
    record.id == "opencode" || stem.as_deref() == Some("opencode")
}

fn console(id: &str, name: &str, description: &str, record: &Record, args: &[&str]) -> Method {
    Method {
        view: AuthMethod {
            id: id.into(),
            name: name.into(),
            description: Some(description.into()),
            terminal: true,
        },
        terminal: Some((
            record.program.clone(),
            args.iter().map(|a| (*a).to_owned()).collect(),
            Vec::new(),
        )),
    }
}

/// Account methods `OpenCode`'s CLI has but its ACP `authMethods` do not list.
pub(super) fn extra_methods(record: &Record) -> Vec<Method> {
    vec![
        console(
            "harness-opencode-add",
            "Add a provider or account",
            "Sign in to another provider (Anthropic, OpenAI, GitHub Copilot, OpenRouter, …) or a second account.",
            record,
            &["auth", "login"],
        ),
        console(
            "harness-opencode-switch",
            "Switch account",
            "Pick which saved account a provider uses.",
            record,
            &["auth", "switch"],
        ),
        console(
            "harness-opencode-logout",
            "Sign out",
            "Remove a saved account.",
            record,
            &["auth", "logout"],
        ),
    ]
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // CSI: ESC [ … final byte in @..~
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// What `opencode auth list` prints (providers and account names), or `None` when it could not run.
pub(super) async fn status(record: &Record, env: &[(String, String)]) -> Option<String> {
    let program = crate::agents::resolve_program(&record.program)?;
    let mut command = tokio::process::Command::new(program);
    command
        .args(["auth", "list"])
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let output = tokio::time::timeout(LIST_TIMEOUT, command.output())
        .await
        .ok()?
        .ok()?;
    let text = strip_ansi(&String::from_utf8_lossy(&output.stdout));
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(if text.to_lowercase().contains("no authenticated") {
        "Not signed in: OpenCode only runs its free models. Sign in to use your own providers."
            .into()
    } else {
        format!(
            "Signed in:\n{}",
            text.chars().take(STATUS_CAP).collect::<String>()
        )
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn ansi_codes_are_removed() {
        assert_eq!(
            super::strip_ansi("\u{1b}[1manthropic\u{1b}[0m  oauth"),
            "anthropic  oauth"
        );
    }
}
