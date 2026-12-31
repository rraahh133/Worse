//! The command inside a shell wrapper. Codex reports what it runs as one quoted line
//! (`"C:\\…\\pwsh.exe" -NoProfile -Command "rg -n x"`) and its adapter unwraps only bash, zsh and sh.

use harness_core_api::ToolCallView;
use serde_json::Value;

/// Splits the next word off `rest` with the POSIX quoting rules. A quote that never closes ends with the text,
/// because stored commands may be clipped.
fn next_word(rest: &mut &str) -> Option<String> {
    let text = rest.trim_start();
    if text.is_empty() {
        *rest = text;
        return None;
    }
    let mut word = String::new();
    let mut quote = None;
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match (quote, c) {
            (None, c) if c.is_whitespace() => {
                *rest = &text[at..];
                return Some(word);
            }
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), c) if q == c => quote = None,
            (None, '\\') => word.extend(chars.next().map(|(_, next)| next)),
            (Some('"'), '\\') => match chars.next() {
                Some((_, next @ ('$' | '`' | '"' | '\\'))) => word.push(next),
                Some((_, '\n')) => {}
                Some((_, next)) => word.extend(['\\', next]),
                None => word.push('\\'),
            },
            (_, c) => word.push(c),
        }
    }
    *rest = "";
    Some(word)
}

/// The command `text` hands to a shell, or `None` when `text` is anything but one wrapped command.
fn bare_command(text: &str) -> Option<String> {
    let mut rest = text;
    let program = next_word(&mut rest)?;
    let program = program.rsplit(['/', '\\']).next()?.to_lowercase();
    let powershell = match program.strip_suffix(".exe").unwrap_or(&program) {
        "pwsh" | "powershell" => true,
        "bash" | "zsh" | "sh" => false,
        _ => return None,
    };
    loop {
        let flag = next_word(&mut rest)?;
        match (powershell, flag.to_lowercase().as_str()) {
            (true, "-command" | "-c") | (false, "-c" | "-lc") => break,
            (true, "-noprofile" | "-nologo" | "-noninteractive") | (false, "-l") => {}
            (true, "-executionpolicy") => {
                next_word(&mut rest)?;
            }
            _ => return None,
        }
    }
    let command = next_word(&mut rest)?;
    let command = command.trim();
    (rest.trim().is_empty() && !command.is_empty()).then(|| command.to_owned())
}

/// Shows the command itself in the title and input of a tool call instead of the shell that runs it.
pub(crate) fn unwrap_shell(tool: &mut ToolCallView) {
    if let Some(command) = bare_command(&tool.title) {
        tool.title = command;
    }
    let Some(raw) = tool.raw_input.as_mut() else {
        return;
    };
    // Every tool call passes here when a session opens: parse only what can hold a wrapper.
    if !raw.contains("\"command\":\"") {
        return;
    }
    let Ok(mut input) = serde_json::from_str::<Value>(raw) else {
        return;
    };
    let command = input
        .get("command")
        .and_then(Value::as_str)
        .and_then(bare_command);
    if let Some(command) = command {
        input["command"] = Value::String(command);
        *raw = input.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::bare_command;

    const PWSH: &str = r#""C:\\Users\\me\\WindowsApps\\pwsh.exe""#;

    #[test]
    fn a_wrapped_command_is_unwrapped() {
        for (wrapped, bare) in [
            (
                r#"-NoProfile -Command "rg -n 'Shot|branch' a.mjs""#,
                "rg -n 'Shot|branch' a.mjs",
            ),
            ("-Command 'git status -s'", "git status -s"),
            (
                r#"-Command "rg \"src=\" D:\\Worse; \$x""#,
                r#"rg "src=" D:\Worse; $x"#,
            ),
            (r#"-Command "node -e 'a("'!b)'"#, "node -e 'a(!b)"),
            ("-Command \"line one\nline two\"", "line one\nline two"),
            (
                "-NoProfile -Command \"cut off in the mid",
                "cut off in the mid",
            ),
        ] {
            let text = format!("{PWSH} {wrapped}");
            assert_eq!(bare_command(&text).as_deref(), Some(bare), "{text}");
        }
        assert_eq!(
            bare_command("/bin/bash -lc 'ls -la'").as_deref(),
            Some("ls -la")
        );
        let git_bash = r#""C:\\Program Files\\Git\\bin\\bash.exe" -c "sed -n '60,90p' a.rs""#;
        assert_eq!(
            bare_command(git_bash).as_deref(),
            Some("sed -n '60,90p' a.rs")
        );
    }

    #[test]
    fn anything_else_is_left_alone() {
        for text in [
            "",
            "rg -n pwsh",
            "Guardian Review",
            "pwsh",
            "pwsh -File build.ps1",
            "powershell.exe -Command \"Get-Process\" | grep x",
            "bash scripts/run.sh",
            "pwsh -Command ''",
        ] {
            assert_eq!(bare_command(text), None, "{text}");
        }
    }
}
