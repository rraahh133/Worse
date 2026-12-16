//! Browser launch for agy's Google sign-in on Linux.
//!
//! An agy account runs with `HOME` pointing at its Harness profile ([`crate::agy_profile`]). When agy opens the
//! sign-in page, the browser inherits that `HOME`: Chromium-based browsers then start a second instance on a
//! profile they do not own and show a black window (seen on Omarchy). The sign-in process therefore gets small
//! `xdg-open` / `x-www-browser` / `www-browser` / `sensible-browser` wrappers first on its `PATH` (and `BROWSER`)
//! that put the user's real `HOME` back before the real opener runs.

use std::path::Path;

/// Openers agy (or the libraries it uses) may call to show a URL.
#[cfg(all(unix, not(target_os = "macos")))]
const OPENERS: &[&str] = &[
    "xdg-open",
    "x-www-browser",
    "www-browser",
    "sensible-browser",
];

/// `env` plus wrappers that open URLs with `real_home` as `HOME` (Linux only; elsewhere `env` unchanged).
// 修复：Omarchy 上 agy 登录时浏览器继承了 profile 的 HOME，打开的是黑屏窗口，无法登录 Google。
#[must_use]
pub fn with_real_home_browser(
    profile: &Path,
    real_home: Option<&Path>,
    env: Vec<(String, String)>,
) -> Vec<(String, String)> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let Some(real_home) = real_home else {
            return env;
        };
        match write_wrappers(&profile.join(".harness-open"), real_home) {
            Ok(Some((dir, browser))) => prepend(env, &dir, &browser),
            Ok(None) => env,
            Err(error) => {
                tracing::warn!(%error, "agy browser wrappers not written");
                env
            }
        }
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let _ = (profile, real_home);
        env
    }
}

/// Writes one wrapper per opener found on PATH; returns the folder and the wrapper to use as `BROWSER`.
#[cfg(all(unix, not(target_os = "macos")))]
fn write_wrappers(
    dir: &Path,
    real_home: &Path,
) -> std::io::Result<Option<(std::path::PathBuf, std::path::PathBuf)>> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir)?;
    let mut browser = None;
    for name in OPENERS {
        let Some(real) = crate::agents::resolve_program(name) else {
            continue;
        };
        // 不要包装自己（PATH 里已有本目录时）。
        if real.starts_with(dir) {
            continue;
        }
        let path = dir.join(name);
        std::fs::write(&path, script(real_home, &real))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        browser.get_or_insert(path);
    }
    Ok(browser.map(|b| (dir.to_path_buf(), b)))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn script(real_home: &Path, real: &Path) -> String {
    let quote = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"));
    format!(
        "#!/bin/sh\n# Written by Harness: opens agy's sign-in page with your own HOME.\nHOME={} exec {} \"$@\"\n",
        quote(real_home),
        quote(real)
    )
}

/// Puts `dir` first on `PATH` (taken from `env`, else the process) and sets `BROWSER`.
#[cfg(all(unix, not(target_os = "macos")))]
fn prepend(mut env: Vec<(String, String)>, dir: &Path, browser: &Path) -> Vec<(String, String)> {
    let current = env
        .iter()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var("PATH").ok())
        .unwrap_or_default();
    env.retain(|(k, _)| k != "PATH" && k != "BROWSER");
    let path = if current.is_empty() {
        dir.to_string_lossy().into_owned()
    } else {
        format!("{}:{current}", dir.to_string_lossy())
    };
    env.push(("PATH".into(), path));
    env.push(("BROWSER".into(), browser.to_string_lossy().into_owned()));
    env
}

#[cfg(all(test, unix, not(target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn wrapper_restores_home_and_path_comes_first() {
        let text = script(Path::new("/home/u"), Path::new("/usr/bin/xdg-open"));
        assert!(text.contains("HOME='/home/u' exec '/usr/bin/xdg-open' \"$@\""));
        let env = prepend(
            vec![("PATH".into(), "/usr/bin".into())],
            Path::new("/p/.harness-open"),
            Path::new("/p/.harness-open/xdg-open"),
        );
        assert!(env.contains(&("PATH".into(), "/p/.harness-open:/usr/bin".into())));
    }
}
