use std::path::Path;

use tokio_util::sync::CancellationToken;

use crate::process_tree::Tree;

use super::{
    shell, str_arg, truncate, Ctx, Duration, Outcome, Stdio, Value, COMMAND_DEFAULT_SECS,
    COMMAND_MAX_SECS, OUTPUT_MAX,
};

impl Ctx<'_> {
    pub(super) async fn run_command(&self, args: &Value) -> Outcome {
        let Some(command) = str_arg(args, "command") else {
            return Outcome::err("command is required");
        };
        let secs = args
            .get("timeout_secs")
            .and_then(Value::as_u64)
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
    let ended = tokio::select! {
        () = token.cancelled() => None,
        ended = tokio::time::timeout(Duration::from_secs(secs), tree.output()) => Some(ended),
    };
    // 超时或取消时结束整棵进程树：以前只杀 shell，cargo/node 等子进程继续在后台运行。
    let (status, stdout, stderr) = match ended {
        Some(Ok(Ok(output))) => output,
        Some(Ok(Err(e))) => return Outcome::err(e.to_string()),
        Some(Err(_)) => {
            tree.kill().await;
            return Outcome::err(format!("timed out after {secs} s"));
        }
        None => {
            tree.kill().await;
            return Outcome::err("cancelled");
        }
    };
    let code = status
        .code()
        .map_or_else(|| "killed".to_owned(), |c| c.to_string());
    let mut text = format!("exit code: {code}\n");
    if !stdout.trim().is_empty() {
        text.push_str(stdout.trim_end());
        text.push('\n');
    }
    if !stderr.trim().is_empty() {
        text.push_str("stderr:\n");
        text.push_str(stderr.trim_end());
    }
    let text = truncate(&text, OUTPUT_MAX);
    if status.success() {
        Outcome::ok(text)
    } else {
        let mut outcome = Outcome::ok(text);
        outcome.ok = false;
        outcome
    }
}
