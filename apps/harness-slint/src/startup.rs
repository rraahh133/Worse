use super::{
    computer_mcp, live_update, release_update, relocation, ui, window_frame, Arc, ExitCode, Path,
    PathBuf, SettingsStore,
};

/// `HARNESS_HOME`, else `~/.harness`.
pub(super) fn harness_home() -> PathBuf {
    if let Some(home) = std::env::var_os("HARNESS_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home);
    }
    let user_home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map_or_else(|| PathBuf::from("."), PathBuf::from);
    user_home.join(".harness")
}

/// The workspace to open: `HARNESS_WORKSPACE`, else the folder Harness was started in from a
/// terminal, else the last workspace, else the home folder. Like Antigravity, a start from the app
/// menu, a shortcut, Finder or the installer never opens the folder holding the executable.
pub(super) fn workspace(last: Option<&str>) -> PathBuf {
    if let Some(dir) = chosen() {
        return dir;
    }
    if let Some(last) = last.map(PathBuf::from).filter(|p| p.is_dir()) {
        return last;
    }
    user_home().unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

fn user_home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

/// The folder this start asks for, when it asks for one.
pub(super) fn chosen() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("HARNESS_WORKSPACE").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    // The exe that owns the shipped files: the source exe when this is a live-update shadow copy.
    let exe_dir = live_update::launch_exe().parent().map(Path::to_path_buf);
    let same = |a: &Path, b: &Path| match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    let system = std::env::var_os("SystemRoot").map(PathBuf::from);
    // 修复：从开始菜单/快捷方式/安装程序启动时，cwd 是安装目录或 System32，不能当成工作区。
    let not_chosen = cwd.parent().is_none()
        || [exe_dir, crate::install::install_dir(), user_home()]
            .iter()
            .flatten()
            .any(|dir| same(dir, &cwd))
        || system.is_some_and(|dir| cwd.starts_with(dir));
    (!not_chosen).then_some(cwd)
}

pub(super) fn prepare_process() {
    #[cfg(unix)]
    crate::unix_path::fix_path();
    select_renderer();
}

pub(super) static RELAUNCH: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

pub(super) fn install_restart_for_update(window: &ui::AppWindow, workspace: &Path) {
    let dir = workspace.to_path_buf();
    let weak = slint::ComponentHandle::as_weak(window);
    window.on_restart_for_update(move || {
        if let Ok(mut slot) = RELAUNCH.lock() {
            *slot = Some(dir.clone());
        }
        // 修复：Omarchy（Wayland）上事件循环退出后窗口仍然映射着，合成器把它标成 "Not responding"；先隐藏窗口。
        if let Some(window) = weak.upgrade() {
            let _ = slint::ComponentHandle::hide(&window);
        }
        let _ = slint::quit_event_loop();
    });
}

/// True once "Restart" for an update was pressed (before `relaunch` consumes it).
pub(super) fn restarting() -> bool {
    RELAUNCH.lock().is_ok_and(|slot| slot.is_some())
}

/// Ends the process without exit handlers. On Linux `exit` can hang in native teardown (GL/Wayland/font
/// threads still holding locks) after an update restart, leaving a frozen window that had to be killed.
// 修复：Omarchy 上更新后重启卡死（Not responding，只能 kill）；新实例已启动后，旧进程直接 SIGKILL 自己。
pub(super) fn hard_exit() -> ! {
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", &std::process::id().to_string()])
            .status();
    }
    std::process::exit(0)
}

pub(super) fn relaunch() {
    let Some(dir) = RELAUNCH.lock().ok().and_then(|mut slot| slot.take()) else {
        // 同 Antigravity：已下载更新时，直接退出也会运行安装程序（装完自动重新打开）。
        let dir = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
        crate::install::run_pending(&dir);
        return;
    };
    // A downloaded installer (Windows update / first install) or the freshly installed copy.
    if crate::install::run_pending(&dir) {
        return;
    }
    // A shadow copy restarts the newest build (its source exe), not itself.
    let exe = release_update::installed_exe().unwrap_or_else(live_update::launch_exe);
    if let Err(error) = std::process::Command::new(exe)
        .current_dir(&dir)
        .env("HARNESS_WORKSPACE", &dir)
        .spawn()
    {
        eprintln!(
            "harness-slint: cannot restart in {}: {error}",
            dir.display()
        );
    }
}

/// Renderer choice (phase-10 Midnight Glass UI §2). Default: Skia rasterizing on the CPU (`skia-software`).
/// It draws exactly what GPU Skia draws (same Skia, same glyph hinting), but repaints only the dirty region
/// (GPU Skia redraws the whole window for every change) and needs no GPU context, which saves memory.
/// `HARNESS_RENDERER=skia` (GPU Skia first) suits very large or high-refresh screens, where scrolling the
/// whole window on the CPU costs more. `femtovg|software` put those first; `SLINT_BACKEND` overrides all.
pub(super) fn select_renderer() {
    if std::env::var_os("SLINT_BACKEND").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let clear = setting_bool(&harness_home(), "/appearance/windowClear", false);
    let order: &[&str] = match std::env::var("HARNESS_RENDERER").as_deref() {
        // See-through window: OpenGL (femtovg) honours the alpha channel on Windows 10 and 11. Skia on the
        // CPU paints an opaque surface, and Skia's DX12 swapchain often offers no alpha mode.
        _ if clear => &["femtovg", "skia", "skia-software", "software"],
        Ok("software") => &["software", "skia-software", "skia", "femtovg"],
        Ok("femtovg") => &["femtovg", "skia-software", "skia", "software"],
        Ok("skia" | "gpu") => &["skia", "skia-software", "femtovg", "software"],
        Ok("skia-software" | "cpu") => &["skia-software", "skia", "femtovg", "software"],
        // No override: Settings › General › GPU rendering decides (on by default).
        _ if gpu_rendering_setting(&harness_home()) => {
            &["skia", "skia-software", "femtovg", "software"]
        }
        _ => &["skia-software", "skia", "femtovg", "software"],
    };
    for &renderer in order {
        match slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name(renderer.into())
            .with_winit_window_attributes_hook(window_frame::attributes)
            .select()
        {
            Ok(()) => {
                let gpu = renderer == "skia" || renderer == "femtovg";
                GPU_RENDERING.store(gpu, std::sync::atomic::Ordering::Relaxed);
                window_frame::set_clear(clear && gpu);
                return;
            }
            Err(error) => eprintln!("harness-slint: {renderer} renderer unavailable: {error}"),
        }
    }
}

/// The window is drawn by a GPU renderer (set once, when the renderer is chosen).
pub(super) static GPU_RENDERING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Whether a GPU renderer draws the window. On the CPU renderer whole-window animation is costly, so an
/// animated wallpaper shows fewer frames there.
pub(crate) fn gpu_rendering() -> bool {
    GPU_RENDERING.load(std::sync::atomic::Ordering::Relaxed)
}

/// `general.gpuRendering` of the settings file. The renderer is chosen before the window and the settings
/// store exist, so this reads the file directly: `<base>/settings.json`, or the one in the relocated data
/// directory named by `<base>/relocated.json`. A missing or unreadable value means "on" (the default).
pub(super) fn gpu_rendering_setting(base: &Path) -> bool {
    setting_bool(base, "/general/gpuRendering", true)
}

/// A boolean of the settings file at a JSON pointer, read before the settings store exists (see
/// `gpu_rendering_setting`); `default` when missing or unreadable.
fn setting_bool(base: &Path, pointer: &str, default: bool) -> bool {
    let read = |path: &Path| -> Option<serde_json::Value> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    };
    let data_dir = read(&base.join(relocation::POINTER_FILE))
        .and_then(|v| v.get("dataDir").and_then(|d| d.as_str()).map(PathBuf::from))
        .filter(|dir| dir.join(relocation::DATA_MARKER).exists())
        .unwrap_or_else(|| base.to_path_buf());
    read(&data_dir.join(harness_settings::SETTINGS_FILE))
        .and_then(|v| v.pointer(pointer).and_then(serde_json::Value::as_bool))
        .unwrap_or(default)
}

/// Gates only (automation builds): `HARNESS_UI_WINDOW_SIZE=<w>x<h>` opens the window at that logical size, so the
/// narrow settings layout can be driven without a resize tool.
#[cfg(feature = "automation")]
pub(super) fn test_window_size(window: &ui::AppWindow) {
    let Some(value) = std::env::var("HARNESS_UI_WINDOW_SIZE").ok() else {
        return;
    };
    let Some((w, h)) = value.split_once('x') else {
        return;
    };
    if let (Ok(w), Ok(h)) = (w.trim().parse::<f32>(), h.trim().parse::<f32>()) {
        slint::ComponentHandle::window(window).set_size(slint::LogicalSize::new(w, h));
    }
}

/// Startup (spec §6.3): applies a relocation scheduled by the previous run, resolves the data directory and opens
/// the one `SettingsStore` of the process, before the first frame (so it already has the stored theme and language).
pub(super) fn boot(base: &Path) -> Option<(PathBuf, Arc<SettingsStore>, PathBuf)> {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("harness-slint: cannot start boot runtime: {error}");
            return None;
        }
    };
    runtime.block_on(async {
        if let Err(error) = relocation::apply_pending(base).await {
            eprintln!("harness-slint: data directory move failed, keeping the old one: {error}");
        }
        let data_dir = relocation::resolve_data_dir(base).await.data_dir;
        let store = match SettingsStore::open(&data_dir).await {
            Ok(store) => store,
            Err(error) => {
                eprintln!("harness-slint: settings store failed: {error}");
                return None;
            }
        };
        let last = store.snapshot().general.last_workspace.clone();
        let workspace = workspace(last.as_deref());
        let resolved = workspace.to_string_lossy().into_owned();
        if last.as_deref() != Some(resolved.as_str()) {
            if let Err(error) = store
                .patch(|s| s.general.last_workspace = Some(resolved))
                .await
            {
                eprintln!("harness-slint: cannot store the workspace: {error}");
            }
        }
        Some((data_dir, Arc::new(store), workspace))
    })
}

/// Helper modes of the single executable (phase-9-parity.md §9.9). Checked before any Slint, settings or tokio
/// setup: a helper process only speaks MCP / ACP on its piped stdio. Under the Windows GUI subsystem the parent's
/// pipes still arrive through `STARTF_USESTDHANDLES`, so std/tokio stdio work unchanged.
pub(super) fn helper_mode() -> Option<ExitCode> {
    use harness_agent_hub::helpers;
    let mut args = std::env::args().skip(1);
    let mode = args.next()?;
    match mode.as_str() {
        helpers::FLAG_MEMORY_MCP => Some(helpers::run_memory_mcp(args)),
        helpers::FLAG_DELEGATE => Some(helpers::run_delegate_mcp()),
        helpers::FLAG_TOOL_GATEWAY => Some(helpers::run_tool_gateway()),
        helpers::FLAG_CONNECTOR_MCP => Some(helpers::run_connector_mcp(args)),
        helpers::FLAG_FIGCRAFT_MCP => Some(harness_agent_hub::figcraft_proxy::run(args)),
        helpers::FLAG_API_AGENT => Some(harness_api_agent::run()),
        helpers::FLAG_COMPUTER_MCP => Some(computer_mcp::run()),
        helpers::FLAG_BROWSER_MCP => Some(harness_browser::run_mcp()),
        helpers::FLAG_WORK_MCP => Some(harness_work::run_mcp()),
        crate::install::FLAG_INSTALL => Some(crate::install::run_cli()),
        _ => None,
    }
}

pub(super) fn install_crash_log(base: &std::path::Path) {
    let dir = base.join("logs");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        let when = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or_default();
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_owned();
        let trace = std::backtrace::Backtrace::force_capture();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("crash.log"))
        {
            let _ = writeln!(
                file,
                "=== panic at unix {when} on thread {thread}\n{info}\n{trace}\n"
            );
        }
        previous(info);
    }));
}
