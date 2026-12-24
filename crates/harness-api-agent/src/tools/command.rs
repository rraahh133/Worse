use std::path::Path;

use tokio_util::sync::CancellationToken;

use crate::process_tree::{Capture, Tree};

use super::{
    shell, str_arg, truncate, Ctx, Duration, Outcome, Stdio, Value, COMMAND_DEFAULT_SECS,
    COMMAND_MAX_SECS, OUTPUT_MAX,
};

impl Ctx<'_> {
    pub(super) async fn run_command(&self, args: &Value) -> Outcome {
        let Some(command) = str_arg(args, "command") else {
            return Outcome::err("command is required");
        };
        let secs = args.get("timeout_secs").and_then(Value::as_u64);
        if self.mode == crate::headless::UNATTENDED {
            return match crate::unattended::run_command(self.cwd, self.token, command, secs).await {
                Ok(text) => Outcome::ok(text),
                Err(text) => Outcome::failed(text),
            };
        }
        let secs = secs
            .unwrap_or(COMMAND_DEFAULT_SECS)
            .clamp(1, COMMAND_MAX_SECS);
        if self.agent.async_tasks() && args.get("background").and_then(Value::as_bool) == Some(true)
        {
            return match crate::background::start_command(
                self.agent,
                self.session,
                self.cwd,
                command,
            ) {
                Ok(text) => Outcome::ok(text),
                Err(text) => Outcome::err(text),
            };
        }
        run_shell(self.cwd, self.token, command, secs).await
    }
}

/// One shell command with a timeout; shared with the web AI apps (`crate::builtin`).
pub(crate) async fn run_shell(
    cwd: &Path,
    token: &CancellationToken,
    command: &str,
    secs: u64,
) -> Outcome {
    let mut process = shell(command);
    process
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut tree = match Tree::spawn(&mut process) {
        Ok(tree) => tree,
        Err(e) => return Outcome::err(format!("cannot start the shell: {e}")),
    };
    let capture = tree.capture();
    let ended = tokio::select! {
        () = token.cancelled() => None,
        ended = tokio::time::timeout(Duration::from_secs(secs), tree.wait()) => Some(ended),
    };
    // 超时或取消时结束整棵进程树：以前只杀 shell，cargo/node 等子进程继续在后台运行。
    let status = match ended {
        Some(Ok(Ok(status))) => status,
        Some(Ok(Err(e))) => return Outcome::err(e.to_string()),
        Some(Err(_)) => {
            tree.kill().await;
            // 修复：超时后原来只返回一句话，命令已经打印的内容全部丢失，模型只能重跑一遍才知道卡在哪里。
            let printed = printed(capture).await;
            let text = if printed.is_empty() {
                format!("timed out after {secs} s and was stopped; it printed nothing")
            } else {
                format!("timed out after {secs} s and was stopped. It printed:\n{printed}")
            };
            return Outcome::err(truncate(&text, OUTPUT_MAX));
        }
        None => {
            tree.kill().await;
            return Outcome::err("cancelled");
        }
    };
    let code = status
        .code()
        .map_or_else(|| "killed".to_owned(), |c| c.to_string());
    let text = format!("exit code: {code}\n{}", printed(capture).await);
    let text = truncate(&text, OUTPUT_MAX);
    if status.success() {
        Outcome::ok(text)
    } else {
        Outcome::failed(text)
    }
}

/// The output of a command as the model reads it.
async fn printed(capture: Capture) -> String {
    let (stdout, stderr) = capture.finish().await;
    let mut text = String::new();
    if !stdout.trim().is_empty() {
        text.push_str(stdout.trim_end());
        text.push('\n');
    }
    if !stderr.trim().is_empty() {
        text.push_str("stderr:\n");
        text.push_str(stderr.trim_end());
    }
    text
}
