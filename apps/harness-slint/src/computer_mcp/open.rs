//! `open`: launch an app, URL, file or folder in one call, then return the screen once its window showed.
//! On Windows it goes through the Run dialog (win+r) like a person: Explorer starts the target, so the new
//! window really comes to the front (a background helper starting it itself is held back by the
//! foreground lock and the window would open behind Harness).

use std::time::Duration;

use serde_json::{json, Value};

use super::Server;

/// Longest target (the Run dialog takes 259 characters; URLs may be longer elsewhere).
const MAX_TARGET: usize = 2_000;
/// An app takes a while to show its window: keep looking this long while the screen has not changed.
const QUIET_MS: u64 = 2_500;
/// Default longest wait for the screen to settle after a launch.
pub(super) const OPEN_SETTLE_MS: u64 = 4_000;

fn target(args: &Value) -> Result<String, String> {
    let target = args
        .get("target")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if target.is_empty() {
        return Err(
            "target is required: a URL, an app (e.g. msedge, notepad), a file or a folder".into(),
        );
    }
    if target.chars().count() > MAX_TARGET || target.contains(['\n', '\r']) {
        return Err("target must be one line of at most 2000 characters".into());
    }
    Ok(target.to_owned())
}

impl Server {
    pub(super) fn open(&mut self, args: &Value) -> Result<Value, String> {
        let target = target(args)?;
        let extra = args
            .get("args")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default();
        let line = if extra.is_empty() {
            target.clone()
        } else {
            format!("{target} {extra}")
        };
        self.launch(&line)?;
        let said = format!("Opened {target}");
        if !super::look(args) {
            return Ok(super::text(&said));
        }
        let mut settle = args.clone();
        if settle.get("wait_ms").is_none() {
            settle["wait_ms"] = json!(OPEN_SETTLE_MS);
        }
        self.after_quiet(&said, &settle, Duration::from_millis(QUIET_MS))
    }

    #[cfg(windows)]
    fn launch(&mut self, line: &str) -> Result<(), String> {
        if line.chars().count() > 259 {
            return Err("the Run dialog takes at most 259 characters; shorten the target".into());
        }
        self.step("key", &json!({"keys": "win+r"}))?;
        // 运行对话框出现需要一点时间；之后用 unicode 直接输入，不受键盘布局影响。
        std::thread::sleep(Duration::from_millis(450));
        self.step("type", &json!({"text": line, "mode": "unicode"}))?;
        self.step("key", &json!({"keys": "enter"}))?;
        Ok(())
    }

    #[cfg(not(windows))]
    fn launch(&mut self, line: &str) -> Result<(), String> {
        let (program, args): (&str, Vec<&str>) = if cfg!(target_os = "macos") {
            let plain = !line.contains("://") && !std::path::Path::new(line).exists();
            if plain {
                ("open", vec!["-a", line])
            } else {
                ("open", vec![line])
            }
        } else {
            ("xdg-open", vec![line])
        };
        self.emit("key", None, &format!("open {line}"));
        let status = std::process::Command::new(program)
            .args(args)
            .status()
            .map_err(|e| format!("{program}: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("{program} could not open {line}"))
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn target_is_checked() {
        assert!(target(&json!({})).is_err());
        assert!(target(&json!({"target": "  "})).is_err());
        assert!(target(&json!({"target": "a\nb"})).is_err());
        assert_eq!(target(&json!({"target": " msedge "})).unwrap(), "msedge");
    }
}
