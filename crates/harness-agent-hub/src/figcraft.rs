//! FigCraft plugin: the user's own FigCraft design app, attached live.
//!
//! Owner of `<home>/plugins/figcraft.json` (`{"cli": "<…>/figcraft-cli.exe", "port": 7979}`). Agents talk to
//! `figcraft-cli mcp --attach PORT`; the user watches the work in the FigCraft window, which must already listen on
//! that port (`figcraft --control PORT`, started from the folder of the CLI). The window opens on the agent's first
//! FigCraft tool call (`figcraft_proxy`), not when a conversation starts.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Server name agents see, and the switch name on the Plugins page.
pub const SERVER: &str = harness_agent_config::overlay::FIGCRAFT_SERVER;
/// Port of the app's loopback control channel unless the setup names another.
pub const DEFAULT_PORT: u16 = 7979;
/// Official downloads.
pub const DOWNLOAD_URL: &str = "https://github.com/storytold/figcraft/releases";
const FILE: &str = "plugins/figcraft.json";
/// How long a freshly started window may take to open its control port.
const START_WAIT: Duration = Duration::from_secs(20);

#[cfg(windows)]
const CLI: &str = "figcraft-cli.exe";
#[cfg(not(windows))]
const CLI: &str = "figcraft-cli";
#[cfg(windows)]
const APP: &str = "figcraft.exe";
#[cfg(not(windows))]
const APP: &str = "figcraft";

/// Where FigCraft is installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setup {
    pub cli: PathBuf,
    #[serde(default = "default_port")]
    pub port: u16,
    /// No window: `figcraft-cli mcp --headless`, confined to the session's project folder.
    #[serde(default)]
    pub headless: bool,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

impl Setup {
    /// The desktop app next to the CLI.
    #[must_use]
    pub fn app(&self) -> PathBuf {
        self.cli.with_file_name(APP)
    }
}

/// Checks a user-given path (the CLI itself, the app, or their folder) and returns the CLI path.
///
/// # Errors
///
/// No `figcraft-cli` or no `figcraft` app in that folder.
pub fn check(path: &Path) -> Result<PathBuf, String> {
    let dir = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    let cli = dir.join(CLI);
    if !cli.is_file() {
        return Err(format!("{CLI} is not in {}", dir.display()));
    }
    if !dir.join(APP).is_file() {
        return Err(format!(
            "{APP} is not in {} (it must sit next to {CLI})",
            dir.display()
        ));
    }
    Ok(cli)
}

/// Finds an installed FigCraft by looking only at the known install folders and `PATH` (no disk search).
#[must_use]
pub fn detect() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for key in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(key) {
            let base = PathBuf::from(base);
            dirs.push(base.join("ArtCraft").join("FigCraft"));
            dirs.push(base.join("FigCraft"));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let programs = PathBuf::from(local).join("Programs");
        dirs.push(programs.join("ArtCraft").join("FigCraft"));
        dirs.push(programs.join("FigCraft"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    #[cfg(not(windows))]
    dirs.extend(["/usr/local/bin", "/usr/bin", "/opt/figcraft"].map(PathBuf::from));
    dirs.iter().find_map(|dir| check(dir).ok())
}

/// The saved setup, if any.
pub async fn load(home: &Path) -> Option<Setup> {
    let bytes = tokio::fs::read(home.join(FILE)).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Saves the setup.
///
/// # Errors
///
/// I/O.
pub async fn save(home: &Path, setup: &Setup) -> std::io::Result<()> {
    let path = home.join(FILE);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let text = serde_json::to_vec_pretty(setup).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    tokio::fs::write(&tmp, text).await?;
    tokio::fs::rename(&tmp, &path).await
}

/// Removes the setup (FigCraft itself stays installed).
///
/// # Errors
///
/// I/O other than a missing file.
pub async fn forget(home: &Path) -> std::io::Result<()> {
    match tokio::fs::remove_file(home.join(FILE)).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The setup when FigCraft is set up, switched on and still installed.
pub async fn active(home: &Path) -> Option<Setup> {
    let off = harness_agent_config::overlay::disabled_builtins(home).await;
    if off.iter().any(|n| n == SERVER) {
        return None;
    }
    load(home).await.filter(|s| s.cli.is_file())
}

/// Arguments of `figcraft-cli` for a session in `cwd`.
#[must_use]
pub fn args(setup: &Setup, cwd: &str) -> Vec<String> {
    if setup.headless {
        [
            "mcp",
            "--headless",
            "--automation-read-root",
            cwd,
            "--automation-write-root",
            cwd,
        ]
        .map(str::to_owned)
        .to_vec()
    } else {
        vec!["mcp".into(), "--attach".into(), setup.port.to_string()]
    }
}

/// ACP entry of the FigCraft server for a new session in `cwd`. Live mode goes through Harness's lazy proxy
/// ([`crate::figcraft_proxy`]), which opens the FigCraft window only when the agent first calls a FigCraft tool;
/// headless mode needs no window.
pub async fn mcp_server(
    home: &Path,
    cwd: &str,
    launch: &crate::helpers::HelperLaunch,
) -> Option<Value> {
    let setup = active(home).await?;
    if !setup.headless {
        if let crate::helpers::HelperLaunch::SelfExe { program } = launch {
            return Some(json!({
                "name": SERVER,
                "command": program.to_string_lossy(),
                "args": [
                    crate::helpers::FLAG_FIGCRAFT_MCP,
                    setup.cli.to_string_lossy(),
                    setup.port.to_string(),
                    cwd,
                ],
                "env": []
            }));
        }
        // 开发构建（独立二进制）没有代理模式：沿用旧行为，先打开窗口。
        let started = setup.clone();
        if let Ok(Err(error)) = tokio::task::spawn_blocking(move || start_app(&started)).await {
            tracing::warn!(%error, "FigCraft window not started");
        }
    }
    Some(json!({
        "name": SERVER,
        "command": setup.cli.to_string_lossy(),
        "args": args(&setup, cwd),
        "env": []
    }))
}

/// Something accepts connections on `127.0.0.1:port` (the FigCraft window's control port).
pub(crate) fn listening(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(400)).is_ok()
}

/// Starts `figcraft --control PORT` (detached, in the CLI's folder) unless something already listens on the port,
/// then waits for the port. One start at a time per process, so parallel sessions open one window.
///
/// # Errors
///
/// The app cannot be started or does not open its port in time.
pub fn start_app(setup: &Setup) -> Result<(), String> {
    static STARTING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = STARTING.lock();
    if listening(setup.port) {
        return Ok(());
    }
    let app = setup.app();
    let mut command = std::process::Command::new(&app);
    command
        .arg("--control")
        .arg(setup.port.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(dir) = app.parent() {
        command.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: the window outlives the agent and Harness.
        command.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    command
        .spawn()
        .map_err(|e| format!("{}: {e}", app.display()))?;
    let deadline = std::time::Instant::now() + START_WAIT;
    while std::time::Instant::now() < deadline {
        if listening(setup.port) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Err(format!(
        "FigCraft did not open port {} within {}s",
        setup.port,
        START_WAIT.as_secs()
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{check, load, save, Setup, APP, CLI, DEFAULT_PORT};

    #[tokio::test]
    async fn setup_round_trips_and_paths_are_checked() {
        let home = std::env::temp_dir().join(format!("harness-figcraft-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        assert!(load(&home).await.is_none());
        let dir = home.join("FigCraft");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(check(&dir).is_err());
        std::fs::write(dir.join(CLI), b"").unwrap();
        assert!(check(&dir).unwrap_err().contains(APP));
        std::fs::write(dir.join(APP), b"").unwrap();
        assert_eq!(check(&dir).unwrap(), dir.join(CLI));
        assert_eq!(check(&dir.join(APP)).unwrap(), dir.join(CLI));
        let setup = Setup {
            cli: dir.join(CLI),
            port: DEFAULT_PORT,
            headless: false,
        };
        assert_eq!(super::args(&setup, "D:/p"), ["mcp", "--attach", "7979"]);
        let headless = Setup {
            headless: true,
            ..setup.clone()
        };
        assert_eq!(super::args(&headless, "D:/p")[1], "--headless");
        save(&home, &setup).await.unwrap();
        assert_eq!(load(&home).await, Some(setup.clone()));
        assert_eq!(setup.app(), dir.join(APP));
        let _ = std::fs::remove_dir_all(&home);
    }
}
