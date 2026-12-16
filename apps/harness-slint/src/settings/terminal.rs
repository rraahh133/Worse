//! Opens a visible terminal that runs a shell script (sign-in consoles for agent CLIs).
//!
//! Linux has no single "open a terminal" command: `x-terminal-emulator` exists only on Debian/Ubuntu, Omarchy
//! and other Hyprland setups use `$TERMINAL` / `xdg-terminal-exec`. Harness tries those first, then the
//! common terminals, and only spawns one that is really installed.

/// A terminal program and the arguments that come before `sh -c <script>`.
#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Launcher {
    pub program: String,
    pub prefix: Vec<&'static str>,
}

/// Exec flag of a known terminal (by file name); `-e` for unknown ones.
#[cfg(all(unix, not(target_os = "macos")))]
fn exec_prefix(name: &str) -> Vec<&'static str> {
    match name {
        "xdg-terminal-exec" | "kitty" | "foot" => Vec::new(),
        "gnome-terminal" | "ptyxis" | "kgx" => vec!["--"],
        "wezterm" => vec!["start", "--"],
        "xfce4-terminal" => vec!["-x"],
        _ => vec!["-e"],
    }
}

/// Terminals to try, in order: `$TERMINAL`, `xdg-terminal-exec`, `x-terminal-emulator`, then common ones.
#[cfg(all(unix, not(target_os = "macos")))]
pub(super) fn candidates(terminal_env: Option<&str>) -> Vec<Launcher> {
    const KNOWN: &[&str] = &[
        "xdg-terminal-exec",
        "x-terminal-emulator",
        "ghostty",
        "alacritty",
        "kitty",
        "foot",
        "wezterm",
        "gnome-terminal",
        "ptyxis",
        "kgx",
        "konsole",
        "xfce4-terminal",
        "xterm",
    ];
    let mut out = Vec::new();
    if let Some(term) = terminal_env.map(str::trim).filter(|t| !t.is_empty()) {
        // `$TERMINAL` may carry its own arguments ("alacritty --class x"): only the program is used.
        if let Some(program) = term.split_whitespace().next() {
            let name = std::path::Path::new(program)
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            out.push(Launcher {
                program: program.to_owned(),
                prefix: exec_prefix(&name),
            });
        }
    }
    for name in KNOWN {
        if !out.iter().any(|l| l.program == *name) {
            out.push(Launcher {
                program: (*name).to_owned(),
                prefix: exec_prefix(name),
            });
        }
    }
    out
}

/// Runs `script` in a new terminal window (it stays open with a shell afterwards).
// 修复：Linux 原来固定调用 x-terminal-emulator，Arch/Omarchy 没有它，登录按钮报 "No such file or directory"。
#[cfg(all(unix, not(target_os = "macos")))]
pub(super) fn open(script: &str) -> std::io::Result<std::process::Child> {
    let terminal = std::env::var("TERMINAL").ok();
    let body = format!("{script}; exec \"${{SHELL:-sh}}\"");
    for launcher in candidates(terminal.as_deref()) {
        let Some(program) = harness_agent_hub::agents::resolve_program(&launcher.program) else {
            continue;
        };
        let spawned = std::process::Command::new(program)
            .args(&launcher.prefix)
            .args(["sh", "-c", &body])
            .spawn();
        if let Ok(child) = spawned {
            return Ok(child);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        format!("no terminal found (set $TERMINAL). Run this in a terminal instead: {script}"),
    ))
}

/// Runs `script` in a new Terminal.app window.
#[cfg(target_os = "macos")]
pub(super) fn open(script: &str) -> std::io::Result<std::process::Child> {
    let apple = script.replace('\\', "\\\\").replace('"', "\\\"");
    std::process::Command::new("osascript")
        .args([
            "-e",
            &format!("tell application \"Terminal\" to do script \"{apple}\""),
            "-e",
            "tell application \"Terminal\" to activate",
        ])
        .spawn()
}

/// Single-quotes `text` for `sh`.
#[cfg(unix)]
pub(super) fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(all(test, unix, not(target_os = "macos")))]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn terminal_env_comes_first_with_its_flag() {
        let list = candidates(Some("ghostty --gtk-single-instance=false"));
        assert_eq!(list[0].program, "ghostty");
        assert_eq!(list[0].prefix, vec!["-e"]);
        assert_eq!(list[1].program, "xdg-terminal-exec");
        assert!(list[1].prefix.is_empty());
        assert_eq!(list.iter().filter(|l| l.program == "ghostty").count(), 1);
    }

    #[test]
    fn debian_alternative_is_still_tried() {
        let list = candidates(None);
        assert!(list.iter().any(|l| l.program == "x-terminal-emulator"));
        let wez = list.iter().find(|l| l.program == "wezterm").unwrap();
        assert_eq!(wez.prefix, vec!["start", "--"]);
    }

    #[test]
    fn quoting_survives_single_quotes() {
        assert_eq!(sh_quote("a'b"), r"'a'\''b'");
    }
}
