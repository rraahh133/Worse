//! Finding and starting the browser. One headless Chromium per Harness home, shared by the app's live view
//! and every agent's MCP server: whoever needs it first starts it, the others attach to the same one.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

/// How long a fresh browser may take to open its `DevTools` port.
const START_TIMEOUT: Duration = Duration::from_secs(20);
/// A launch lock older than this was left by a process that died while starting the browser.
const STALE_LOCK: Duration = Duration::from_secs(40);
/// Viewport of the headless window (CSS pixels).
pub const VIEWPORT: (u32, u32) = (1280, 800);

/// `<home>/browser`: the profile, the launch lock, the active tab and the last agent action.
#[must_use]
pub fn browser_dir(home: &Path) -> PathBuf {
    home.join("browser")
}

fn profile_dir(home: &Path) -> PathBuf {
    browser_dir(home).join("profile")
}

fn port_file(home: &Path) -> PathBuf {
    profile_dir(home).join("DevToolsActivePort")
}

/// A Chromium-family browser on this machine: `HARNESS_BROWSER`, else Edge or Chrome.
#[must_use]
pub fn find_browser() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("HARNESS_BROWSER").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(path));
    }
    candidates().into_iter().find(|p| p.is_file())
}

#[cfg(windows)]
fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for (var, rest) in [
        (
            "ProgramFiles(x86)",
            r"Microsoft\Edge\Application\msedge.exe",
        ),
        ("ProgramFiles", r"Microsoft\Edge\Application\msedge.exe"),
        ("ProgramFiles", r"Google\Chrome\Application\chrome.exe"),
        ("ProgramFiles(x86)", r"Google\Chrome\Application\chrome.exe"),
        ("LOCALAPPDATA", r"Google\Chrome\Application\chrome.exe"),
        ("LOCALAPPDATA", r"Chromium\Application\chrome.exe"),
    ] {
        if let Some(base) = std::env::var_os(var) {
            out.push(PathBuf::from(base).join(rest));
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn candidates() -> Vec<PathBuf> {
    [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn candidates() -> Vec<PathBuf> {
    let names = [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "microsoft-edge",
        "microsoft-edge-stable",
        "brave-browser",
    ];
    let paths: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    names
        .iter()
        .flat_map(|n| paths.iter().map(move |dir| dir.join(n)))
        .collect()
}

/// `(port, ws url)` from the profile's `DevToolsActivePort`.
async fn endpoint(home: &Path) -> Option<(u16, String)> {
    let text = tokio::fs::read_to_string(port_file(home)).await.ok()?;
    let mut lines = text.lines();
    let port: u16 = lines.next()?.trim().parse().ok()?;
    let path = lines.next()?.trim();
    Some((port, format!("ws://127.0.0.1:{port}{path}")))
}

async fn answers(port: u16) -> bool {
    matches!(
        tokio::time::timeout(
            Duration::from_secs(1),
            tokio::net::TcpStream::connect(("127.0.0.1", port))
        )
        .await,
        Ok(Ok(_))
    )
}

/// The running browser's endpoint, if one runs.
pub async fn running(home: &Path) -> Option<String> {
    let (port, url) = endpoint(home).await?;
    answers(port).await.then_some(url)
}

/// Closes the running browser (every tab), if one runs; on a thread of its own. The next agent tool or the
/// widget starts a fresh one.
pub fn shutdown(home: PathBuf) {
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        runtime.block_on(async {
            let Some(url) = running(&home).await else {
                return;
            };
            let Ok((cdp, _events)) = crate::cdp::Cdp::connect(&url).await else {
                return;
            };
            let info = cdp.call("SystemInfo.getProcessInfo", serde_json::json!({}), None);
            let pid = info.await.ok().and_then(|v| {
                let list = v.get("processInfo")?.as_array()?.clone();
                list.iter()
                    .find(|p| p.get("type").and_then(|t| t.as_str()) == Some("browser"))
                    .and_then(|p| p.get("id")?.as_u64())
            });
            let close = cdp.call("Browser.close", serde_json::json!({}), None);
            let _ = tokio::time::timeout(Duration::from_secs(3), close).await;
            for _ in 0..12 {
                if running(&home).await.is_none() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            // 浏览器卡死不响应关闭：按进程号强制结束。
            if let Some(pid) = pid {
                kill(pid);
            }
        });
    });
}

#[cfg(windows)]
fn kill(pid: u64) {
    use std::os::windows::process::CommandExt;
    let _ = Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .creation_flags(0x0800_0000)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(unix)]
fn kill(pid: u64) {
    let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
}

/// The browser's endpoint, starting it when none runs.
///
/// # Errors
/// No browser is installed, or it did not start in time.
pub async fn ensure(home: &Path) -> Result<String, String> {
    if let Some(url) = running(home).await {
        return Ok(url);
    }
    let dir = browser_dir(home);
    tokio::fs::create_dir_all(profile_dir(home))
        .await
        .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let lock = dir.join("launch.lock");
    let deadline = tokio::time::Instant::now() + START_TIMEOUT;
    // Another process (the app or another agent) may be starting it right now: wait for it instead.
    loop {
        if std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
            .is_ok()
        {
            break;
        }
        if let Some(url) = running(home).await {
            return Ok(url);
        }
        let stale = std::fs::metadata(&lock)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age > STALE_LOCK);
        if stale {
            let _ = std::fs::remove_file(&lock);
        }
        if tokio::time::Instant::now() > deadline {
            return Err("the browser is still starting; try again in a moment".into());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let result = start(home).await;
    let _ = std::fs::remove_file(&lock);
    result
}

async fn start(home: &Path) -> Result<String, String> {
    if let Some(url) = running(home).await {
        return Ok(url);
    }
    let program = find_browser().ok_or(
        "no Chromium browser found (Microsoft Edge or Google Chrome); install one or set HARNESS_BROWSER",
    )?;
    let _ = std::fs::remove_file(port_file(home));
    let mut command = Command::new(&program);
    command
        .arg("--headless=new")
        .arg("--remote-debugging-port=0")
        .arg(format!(
            "--user-data-dir={}",
            profile_dir(home).to_string_lossy()
        ))
        .arg(format!("--window-size={},{}", VIEWPORT.0, VIEWPORT.1))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-features=Translate,MediaRouter",
            "--mute-audio",
            "about:blank",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    spawn_detached(&mut command).map_err(|e| format!("cannot start {}: {e}", program.display()))?;
    let deadline = tokio::time::Instant::now() + START_TIMEOUT;
    while tokio::time::Instant::now() < deadline {
        if let Some(url) = running(home).await {
            return Ok(url);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Err(format!(
        "{} did not open its DevTools port in time",
        program.display()
    ))
}

/// The browser outlives the process that started it (an agent's MCP server ends with its session).
#[cfg(windows)]
fn spawn_detached(command: &mut Command) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let base = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;
    // A job that forbids breakaway refuses the flag: start inside the job then.
    if command
        .creation_flags(base | CREATE_BREAKAWAY_FROM_JOB)
        .spawn()
        .is_ok()
    {
        return Ok(());
    }
    command.creation_flags(base).spawn().map(|_| ())
}

#[cfg(unix)]
fn spawn_detached(command: &mut Command) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    command.process_group(0).spawn().map(|_| ())
}
