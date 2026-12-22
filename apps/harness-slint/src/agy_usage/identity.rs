//! What this app calls itself towards Cloud Code: the agy CLI installed here.

use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

/// Version of the installed agy, once asked.
static VERSION: OnceLock<String> = OnceLock::new();

/// Asks the installed agy for its version, once per run. Without an answer the built-in one is used.
pub(super) async fn prepare() {
    if VERSION.get().is_some() {
        return;
    }
    let Some(exe) = super::refresh::agy_exe() else {
        return;
    };
    let mut command = tokio::process::Command::new(exe);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let answer = tokio::time::timeout(Duration::from_secs(10), command.output()).await;
    let found = answer
        .ok()
        .and_then(Result::ok)
        .and_then(|output| version_in(&String::from_utf8_lossy(&output.stdout)));
    // 问不到也记住结果，避免每次刷新额度都启动一次 agy。
    let _ = VERSION.set(found.unwrap_or_else(built_in));
}

fn built_in() -> String {
    harness_config::product().agy_cli_version.clone()
}

pub(super) fn version() -> String {
    VERSION.get().cloned().unwrap_or_else(built_in)
}

/// `1.5.24` in the output of `agy --version`.
fn version_in(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|word| word.trim_start_matches('v'))
        .find(|word| {
            word.split('.').count() == 3
                && word
                    .split('.')
                    .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::version_in;

    #[test]
    fn the_version_is_found_in_any_wording() {
        assert_eq!(version_in("1.5.24\n").as_deref(), Some("1.5.24"));
        assert_eq!(
            version_in("agy version v2.0.1 (abc)").as_deref(),
            Some("2.0.1")
        );
        assert_eq!(version_in("agy 1.5"), None);
        assert_eq!(version_in(""), None);
    }
}
