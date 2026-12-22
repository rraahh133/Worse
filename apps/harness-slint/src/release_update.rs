//! Release update: checks the newest GitHub release, downloads the build for this platform in the background,
//! replaces the installed executable and raises `update-ready` so the UI offers a restart.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

mod checksum;

const NO_UPDATE_ENV: &str = "HARNESS_NO_UPDATE";
const FIRST_CHECK: Duration = Duration::from_secs(20);
const CHECK_EVERY: Duration = Duration::from_secs(3 * 60 * 60);

static INSTALLED: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The app version: the release tag (`HARNESS_VERSION`, set by the release workflow), else Cargo's version.
// 修复：v0.1.24 从 Cargo.toml 仍是 0.1.23 的提交构建，程序以为自己是 0.1.23，于是不停下载安装 v0.1.24。
pub(crate) const VERSION: &str = match option_env!("HARNESS_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// `https://github.com/<owner>/<repo>/releases` of this build.
fn releases() -> String {
    let repo = &harness_config::product().release_repo;
    format!("https://github.com/{repo}/releases")
}

struct Package {
    asset: &'static str,
    member: &'static str,
}

fn package() -> Option<Package> {
    #[cfg(windows)]
    if crate::install::is_installed() {
        // 安装版不直接替换 exe：下载安装程序，退出后静默运行（empty member = installer）。
        return Some(Package {
            asset: crate::install::win::SETUP_ASSET,
            member: "",
        });
    }
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some(Package {
            asset: "Worse-Harness-windows-x64.zip",
            member: "Worse-Harness.exe",
        })
    } else if cfg!(target_os = "macos") {
        Some(Package {
            asset: "Worse-Harness-macos-universal.zip",
            member: "Harness.app/Contents/MacOS/harness-slint",
        })
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(Package {
            asset: "Worse-Harness-linux-x64.tar.gz",
            member: "Worse-Harness-linux-x64/worse-harness",
        })
    } else {
        None
    }
}

#[must_use]
pub fn installed_exe() -> Option<PathBuf> {
    INSTALLED.lock().ok().and_then(|slot| slot.clone())
}

fn parse_version(text: &str) -> Option<Vec<u64>> {
    let core = text.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next()?;
    let parts: Option<Vec<u64>> = core.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty())
}

fn is_newer(tag: &str, current: &str) -> bool {
    match (parse_version(tag), parse_version(current)) {
        (Some(tag), Some(current)) => tag > current,
        _ => false,
    }
}

pub(crate) fn is_dev_build(exe: &Path) -> bool {
    exe.components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("target"))
}

fn marker() -> PathBuf {
    crate::harness_home()
        .join("bin")
        .join("release-installed.txt")
}

/// Tag whose installer was last started (written when it starts, so an unused download does not count).
#[cfg(windows)]
fn setup_marker() -> PathBuf {
    crate::harness_home().join("bin").join("setup-started.txt")
}

pub fn watch(window: slint::Weak<crate::ui::AppWindow>) {
    if std::env::var_os(NO_UPDATE_ENV).is_some_and(|v| !v.is_empty())
        || std::env::var_os("HARNESS_UI_CORE").is_some_and(|v| !v.is_empty())
        || cfg!(feature = "automation")
        || (cfg!(windows) && !crate::live_update::is_shadow() && !crate::install::is_installed())
    {
        return;
    }
    let Some(package) = package() else {
        return;
    };
    let target = crate::live_update::launch_exe();
    if is_dev_build(&target) {
        return;
    }
    std::thread::Builder::new()
        .name("harness-release-update".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            std::thread::sleep(FIRST_CHECK);
            loop {
                // 已移除 Nightly 通道：所有用户都只走正式 Release。
                let result = runtime.block_on(check(&package, &target));
                match result {
                    Ok(true) => {
                        let weak = window.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(window) = weak.upgrade() {
                                window.set_update_ready(true);
                            }
                        });
                        return;
                    }
                    Ok(false) => {}
                    Err(error) => eprintln!("harness-slint: release update: {error}"),
                }
                std::thread::sleep(CHECK_EVERY);
            }
        })
        .ok();
}

fn http() -> Result<reqwest::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .user_agent(concat!("harness/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("http client: {e}"))
}

/// Body of `url`, or `None` when the release has no such asset.
async fn fetch(client: &reqwest::Client, url: &str) -> Result<Option<Vec<u8>>, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("download: {e}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let bytes = response
        .error_for_status()
        .map_err(|e| format!("download: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("download: {e}"))?;
    Ok(Some(bytes.to_vec()))
}

/// The newest installer in `%LOCALAPPDATA%\worse-harness-updater`, downloaded when missing.
#[cfg(windows)]
pub(crate) async fn download_setup() -> Result<PathBuf, String> {
    let client = http()?;
    let (tag, url) = latest(&client, crate::install::win::SETUP_ASSET).await?;
    setup_for(&client, &tag, url.as_deref()).await
}

#[cfg(windows)]
async fn setup_for(
    client: &reqwest::Client,
    tag: &str,
    url: Option<&str>,
) -> Result<PathBuf, String> {
    let dir = crate::install::win::updater_dir();
    let path = dir.join(format!("Worse-Harness-setup-{tag}.exe"));
    if path.is_file() {
        return Ok(path);
    }
    let missing = || format!("release {tag} has no Windows installer yet");
    let bytes = checksum::fetch(client, url.ok_or_else(missing)?)
        .await?
        .ok_or_else(missing)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // Older installers are no longer needed.
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(entry.path());
    }
    let part = path.with_extension("part");
    std::fs::write(&part, bytes).map_err(|e| format!("{}: {e}", part.display()))?;
    std::fs::rename(&part, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Newest release tag and the download URL of `asset` in it.
async fn latest(client: &reqwest::Client, asset: &str) -> Result<(String, Option<String>), String> {
    // 修复：api.github.com 未登录时每个 IP 每小时只有 60 次，共享 IP 上常返回 403，更新永远检查不到。
    // 先从公开 release 页面的跳转拿版本号，下载地址按固定命名拼出；跳转失败才查 API。
    Ok(match latest_tag().await {
        Ok(tag) => {
            let url = format!("{}/download/{tag}/{asset}", releases());
            (tag, Some(url))
        }
        Err(page) => {
            let repo = &harness_config::product().release_repo;
            let release: serde_json::Value = client
                .get(format!(
                    "https://api.github.com/repos/{repo}/releases/latest"
                ))
                .header("Accept", "application/vnd.github+json")
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .map_err(|e| format!("latest release: {page}; {e}"))?
                .json()
                .await
                .map_err(|e| format!("latest release: {e}"))?;
            let tag = release
                .get("tag_name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let url = asset_url(&release, asset).map(str::to_owned);
            (tag, url)
        }
    })
}

async fn check(package: &Package, target: &Path) -> Result<bool, String> {
    let client = http()?;
    let (tag, url) = latest(&client, package.asset).await?;
    if !is_newer(&tag, VERSION) {
        return Ok(false);
    }
    #[cfg(windows)]
    if package.member.is_empty() {
        // 修复：安装程序已为这个版本运行过、版本却没变（发布包自报旧版本），再装只会无限循环。
        if std::fs::read_to_string(setup_marker()).is_ok_and(|done| done.trim() == tag) {
            return Err(format!(
                "{tag} was installed but this build still reports {VERSION}"
            ));
        }
        // 同 Antigravity：下载新安装程序，点“重启”后退出并静默安装，安装完自动重新打开。
        let setup = setup_for(&client, &tag, url.as_deref()).await?;
        crate::install::set_pending(setup, crate::install::win::setup_args(true));
        crate::install::set_pending_marker(setup_marker(), tag);
        return Ok(true);
    }
    if std::fs::read_to_string(marker()).is_ok_and(|done| done.trim() == tag) {
        remember(target);
        return Ok(true);
    }
    let Some(url) = url else {
        return Ok(false);
    };
    let Some(bytes) = checksum::fetch(&client, &url).await? else {
        return Ok(false);
    };
    let target = target.to_path_buf();
    let member = package.member;
    let asset = package.asset;
    tokio::task::spawn_blocking(move || install(&bytes, asset, member, &target, &tag))
        .await
        .map_err(|e| format!("install: {e}"))??;
    Ok(true)
}

/// Release tag from the redirect of the public "latest release" page (`…/releases/tag/v0.1.10`).
async fn latest_tag() -> Result<String, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("harness/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let response = client
        .get(format!("{}/latest", releases()))
        .send()
        .await
        .map_err(|e| format!("latest release page: {e}"))?;
    response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .and_then(tag_of)
        .ok_or_else(|| format!("latest release page: HTTP {}", response.status()))
}

fn tag_of(location: &str) -> Option<String> {
    let tag = location.rsplit_once("/tag/")?.1.trim_end_matches('/');
    (parse_version(tag).is_some() && !tag.contains('/')).then(|| tag.to_owned())
}

fn asset_url<'a>(release: &'a serde_json::Value, name: &str) -> Option<&'a str> {
    release
        .get("assets")?
        .as_array()?
        .iter()
        .find(|asset| asset.get("name").and_then(serde_json::Value::as_str) == Some(name))?
        .get("browser_download_url")?
        .as_str()
}

fn remember(target: &Path) {
    if let Ok(mut slot) = INSTALLED.lock() {
        *slot = Some(target.to_path_buf());
    }
}

fn install(
    bytes: &[u8],
    asset: &str,
    member: &str,
    target: &Path,
    tag: &str,
) -> Result<(), String> {
    let work = crate::harness_home().join("bin").join("release-download");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let archive = work.join(asset);
    std::fs::write(&archive, bytes).map_err(|e| format!("{}: {e}", archive.display()))?;
    let mut tar = std::process::Command::new("tar");
    tar.arg("-xf").arg(&archive).arg("-C").arg(&work);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        tar.creation_flags(0x0800_0000);
    }
    let status = tar.status().map_err(|e| format!("tar: {e}"))?;
    if !status.success() {
        return Err(format!("tar failed: {status}"));
    }
    let fresh = work.join(member);
    if !fresh.is_file() {
        return Err(format!("{member} missing in {asset}"));
    }
    let staged = target.with_extension("update");
    std::fs::copy(&fresh, &staged).map_err(|e| format!("{}: {e}", staged.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755));
    }
    let moved = free_running_exe(target)?;
    if let Err(error) = std::fs::rename(&staged, target) {
        let _ = std::fs::remove_file(&staged);
        if let Some(old) = moved {
            let _ = std::fs::rename(old, target);
        }
        return Err(format!("{}: {error}", target.display()));
    }
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::write(marker(), tag);
    remember(target);
    Ok(())
}

/// Moves the running installed exe aside to `<exe>.old` (Windows lets a running exe be renamed, not
/// overwritten); `cleanup_replaced_exe` deletes it on the next start. Portable installs run from a shadow copy,
/// so their exe is free.
fn free_running_exe(target: &Path) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    if crate::install::is_installed() {
        if let Some(name) = target.file_name() {
            let mut old = name.to_os_string();
            old.push(".old");
            let old = target.with_file_name(old);
            let _ = std::fs::remove_file(&old);
            std::fs::rename(target, &old).map_err(|e| format!("{}: {e}", target.display()))?;
            return Ok(Some(old));
        }
    }
    let _ = target;
    Ok(None)
}

#[cfg(test)]
mod tests;
