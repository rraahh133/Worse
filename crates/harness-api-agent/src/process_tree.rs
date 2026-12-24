//! A shell command together with every process it starts. Killing only the shell leaves `cargo`, `node` or a dev
//! server running, so a timeout, a cancel or a dropped call ends the whole tree.

use std::io;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};
use tokio::task::JoinHandle;

/// Bytes kept of each end of a stream; the text a model gets is far shorter.
const KEEP: usize = 2 * 1024 * 1024;
/// After the shell ended, how long its last output may take. A program it left running keeps the pipe open.
const DRAIN: Duration = Duration::from_secs(2);

#[cfg(unix)]
mod foreground;

pub struct Tree {
    child: Child,
    ended: bool,
}

impl Tree {
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        #[cfg(unix)]
        command.process_group(0);
        // 不用 kill_on_drop：它先杀掉 shell，之后就找不到子进程了；由 Drop 结束整棵树。
        let child = command.stdin(Stdio::null()).spawn()?;
        Ok(Self {
            child,
            ended: false,
        })
    }

    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        let status = self.child.wait().await;
        self.ended = status.is_ok();
        status
    }

    pub async fn kill(&mut self) {
        if let Some(pid) = self.child.id().filter(|_| !self.ended) {
            #[cfg(windows)]
            let _ = Command::from(killer(pid)).status().await;
            #[cfg(unix)]
            foreground::kill_group(pid);
        }
        let _ = self.child.kill().await;
        self.ended = true;
    }

    /// Stops what the command waits for; jobs it put in the background (`cmd &`) go on. Windows has no such
    /// difference: everything ends.
    pub async fn stop_foreground(&mut self) {
        #[cfg(windows)]
        self.kill().await;
        #[cfg(unix)]
        if !self.ended {
            foreground::stop(&mut self.child).await;
            self.ended = true;
        }
    }

    /// Starts collecting stdout and stderr (set to pipes by the caller).
    pub fn capture(&mut self) -> Capture {
        Capture {
            out: Reader::start(self.child.stdout.take()),
            err: Reader::start(self.child.stderr.take()),
        }
    }
}

/// What a running command prints. Independent of the [`Tree`], so it is still there after a timeout.
pub struct Capture {
    out: Reader,
    err: Reader,
}

impl Capture {
    /// Stdout and stderr; call it once the command ended.
    pub async fn finish(self) -> (String, String) {
        tokio::join!(self.out.finish(), self.err.finish())
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        if self.ended {
            return;
        }
        #[cfg(windows)]
        let started = (self.child.id()).is_some_and(|pid| killer(pid).spawn().is_ok());
        // 修复：原来靠外部程序 `kill`；精简容器里没有它，超时后只有 shell 结束，子进程一直占着 CPU。
        #[cfg(unix)]
        let started = self.child.id().is_some_and(foreground::kill_group);
        if !started {
            let _ = self.child.start_kill();
        }
    }
}

/// The command that ends the tree of `pid`, which must still be running.
#[cfg(windows)]
fn killer(pid: u32) -> std::process::Command {
    use std::os::windows::process::CommandExt as _;
    let mut command = std::process::Command::new("taskkill");
    command
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .creation_flags(crate::tools::CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// Start and end of a stream; the middle of a very long one is dropped as it arrives.
#[derive(Default)]
struct Kept {
    head: Vec<u8>,
    tail: Vec<u8>,
    cut: bool,
}

impl Kept {
    fn add(&mut self, mut bytes: &[u8]) {
        let room = KEEP.saturating_sub(self.head.len()).min(bytes.len());
        self.head.extend_from_slice(&bytes[..room]);
        bytes = &bytes[room..];
        self.tail.extend_from_slice(bytes);
        if self.tail.len() > 2 * KEEP {
            self.tail.drain(..self.tail.len() - KEEP);
            self.cut = true;
        }
    }

    fn text(&self) -> String {
        if !self.cut {
            let all = [self.head.as_slice(), &self.tail].concat();
            return String::from_utf8_lossy(&all).into_owned();
        }
        let (head, tail) = (&self.head, &self.tail);
        format!(
            "{}\n… [output truncated] …\n{}",
            String::from_utf8_lossy(head),
            String::from_utf8_lossy(tail)
        )
    }
}

struct Reader {
    kept: Arc<Mutex<Kept>>,
    task: JoinHandle<()>,
}

impl Reader {
    fn start(stream: Option<impl AsyncRead + Unpin + Send + 'static>) -> Self {
        let kept = Arc::new(Mutex::new(Kept::default()));
        let shared = Arc::clone(&kept);
        let task = tokio::spawn(async move {
            let Some(mut stream) = stream else { return };
            let mut buf = vec![0; 64 * 1024];
            while let Ok(n @ 1..) = stream.read(&mut buf).await {
                shared
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .add(&buf[..n]);
            }
        });
        Self { kept, task }
    }

    async fn finish(mut self) -> String {
        let _ = tokio::time::timeout(DRAIN, &mut self.task).await;
        self.kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .text()
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{Kept, KEEP};
    use crate::tools::builtin;
    use serde_json::json;
    use std::time::{Duration, Instant};

    #[test]
    fn long_output_keeps_both_ends() {
        let mut kept = Kept::default();
        kept.add(b"first ");
        for _ in 0..80 {
            kept.add(&vec![b'x'; 100 * 1024]);
        }
        kept.add(b" last");
        assert!(kept.head.len() + kept.tail.len() <= 3 * KEEP + 100 * 1024);
        let text = kept.text();
        assert!(
            text.starts_with("first ") && text.ends_with(" last") && text.contains("truncated")
        );
        let mut short = Kept::default();
        short.add("é".as_bytes());
        assert_eq!(short.text(), "é");
    }

    /// The grandchild writes a file after the timeout; with only the shell killed the file appeared.
    #[tokio::test]
    async fn a_timeout_ends_what_the_shell_started() {
        let dir = std::env::temp_dir().join(format!("tree-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let command = if cfg!(windows) {
            "cmd /c \"ping -n 5 127.0.0.1 >nul & echo late > late.txt\""
        } else {
            "sh -c 'sleep 4; echo late > late.txt'; true"
        };
        let started = Instant::now();
        let args = json!({"command": command, "timeout_secs": 2});
        let (ok, text) = builtin::run("run_command", &args, &dir, 60).await;
        assert!(!ok && text.contains("timed out"), "{text}");
        assert!(started.elapsed() < Duration::from_secs(4));
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert!(!dir.join("late.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_timeout_keeps_what_was_printed() {
        let command = if cfg!(windows) {
            "echo step-one; ping -n 20 127.0.0.1 | Out-Null"
        } else {
            "echo step-one; sleep 20"
        };
        let args = json!({"command": command, "timeout_secs": 4});
        let (ok, text) = builtin::run("run_command", &args, &std::env::temp_dir(), 60).await;
        assert!(
            !ok && text.contains("timed out after 4 s") && text.contains("step-one"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn a_program_left_running_does_not_hold_the_answer() {
        let command = if cfg!(windows) {
            "Start-Process -NoNewWindow ping -ArgumentList '-n','8','127.0.0.1'; echo ready"
        } else {
            "sleep 8 & echo ready"
        };
        let started = Instant::now();
        let args = json!({"command": command, "timeout_secs": 30});
        let (ok, text) = builtin::run("run_command", &args, &std::env::temp_dir(), 60).await;
        assert!(ok && text.contains("ready"), "{text}");
        assert!(
            started.elapsed() < Duration::from_secs(7),
            "{:?}",
            started.elapsed()
        );
    }
}
