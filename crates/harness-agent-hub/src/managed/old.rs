//! Installs of an owned agent outside `<home>/tools/acp`: what is there, and removing exactly that.
//!
//! Only these are ever looked at: the npm global package of a known adapter, the `agy` program its own installer
//! puts into the user's folder, and the copies earlier Harness versions kept under `<home>/tools`.

use std::path::{Path, PathBuf};

use crate::setup::KnownCli;

/// First words of the small `agy` starter Harness leaves where the program was.
const MARKER: &str = "Written by Harness";

/// Where to look (tests pass their own folders).
pub(super) struct Places {
    /// Directories of PATH.
    pub(super) path: Vec<PathBuf>,
    /// The `agy` program of the user's own install.
    pub(super) agy: Option<PathBuf>,
    /// `<home>/tools`.
    pub(super) tools: PathBuf,
}

impl Places {
    pub(super) fn of_user(tools: PathBuf) -> Self {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        Self {
            path: std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).collect())
                .unwrap_or_default(),
            agy: if cfg!(windows) {
                var("LOCALAPPDATA").map(|d| d.join("agy").join("bin").join("agy.exe"))
            } else {
                var("HOME").map(|d| d.join(".local").join("bin").join("agy"))
            },
            tools,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum What {
    /// A package in the npm global folder `prefix`.
    Npm {
        package: &'static str,
        prefix: PathBuf,
    },
    /// The user's `agy` program.
    Agy(PathBuf),
    /// A folder of an earlier Harness version.
    Folder(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Old {
    /// Launch program of the agent.
    pub(super) program: &'static str,
    pub(super) version: Option<String>,
    pub(super) what: What,
    /// Harness put it there itself, so it goes without asking.
    pub(super) ours: bool,
}

impl Old {
    pub(super) fn place(&self) -> &Path {
        match &self.what {
            What::Npm { prefix, .. } => prefix,
            What::Agy(path) | What::Folder(path) => path,
        }
    }
}

fn package_dir(prefix: &Path, package: &str) -> PathBuf {
    let modules = if cfg!(windows) {
        prefix.join("node_modules")
    } else {
        prefix.join("lib").join("node_modules")
    };
    modules.join(package)
}

fn package_version(prefix: &Path, package: &str) -> Option<String> {
    let bytes = std::fs::read(package_dir(prefix, package).join("package.json")).ok()?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    json["version"].as_str().map(str::to_owned)
}

/// Every install of `known` outside the owned folder.
pub(super) fn find(known: &KnownCli, places: &Places) -> Vec<Old> {
    let mut found = Vec::new();
    if let Some(package) = known.package {
        let own = places.tools.join("npm");
        let on_path = places.path.iter().filter_map(|dir| {
            if cfg!(windows) {
                Some(dir.clone())
            } else {
                dir.parent().map(Path::to_path_buf)
            }
        });
        let mut seen = Vec::new();
        for prefix in on_path.chain(std::iter::once(own.clone())) {
            if seen.contains(&prefix) || !package_dir(&prefix, package).is_dir() {
                continue;
            }
            seen.push(prefix.clone());
            found.push(Old {
                program: known.program,
                version: package_version(&prefix, package),
                ours: prefix == own,
                what: What::Npm { package, prefix },
            });
        }
    }
    if known.program == "agy" {
        if let Some(path) = places
            .agy
            .as_ref()
            .filter(|p| p.is_file() && !is_starter(p))
        {
            found.push(Old {
                program: known.program,
                version: None,
                what: What::Agy(path.clone()),
                ours: false,
            });
        }
        let own = places.tools.join("agy");
        if own.is_dir() {
            found.push(Old {
                program: known.program,
                version: None,
                what: What::Folder(own),
                ours: true,
            });
        }
    }
    found
}

/// Removes one old install. `owned` is the Harness copy that takes its place.
pub(super) async fn remove(old: &Old, owned: &Path) -> Result<(), String> {
    match &old.what {
        What::Npm { package, prefix } => {
            let npm = crate::setup::npm_command().ok_or("npm was not found")?;
            let place = prefix.to_string_lossy();
            let args = ["uninstall", "-g", "--prefix", place.as_ref(), package];
            crate::setup::npm_output(&npm, &args).await?;
            if package_dir(prefix, package).join("package.json").is_file() {
                return Err(format!("npm left {package} in {place}"));
            }
            Ok(())
        }
        What::Agy(path) => {
            std::fs::remove_file(path).map_err(|e| in_use(path, &e))?;
            write_starter(path, owned)
        }
        What::Folder(path) => std::fs::remove_dir_all(path).map_err(|e| in_use(path, &e)),
    }
}

fn in_use(path: &Path, error: &std::io::Error) -> String {
    format!(
        "{} could not be removed; close every terminal that runs it ({error})",
        path.display()
    )
}

/// The starter that stands in for the user's `agy` program: `agy.cmd` on Windows, `agy` elsewhere.
fn starter_path(agy: &Path) -> PathBuf {
    if cfg!(windows) {
        agy.with_extension("cmd")
    } else {
        agy.to_path_buf()
    }
}

fn is_starter(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() < 4096)
        && std::fs::read_to_string(path).is_ok_and(|text| text.contains(MARKER))
}

fn write_starter(agy: &Path, owned: &Path) -> Result<(), String> {
    let path = starter_path(agy);
    let mut target = owned.to_string_lossy().into_owned();
    let text = if cfg!(windows) {
        // cmd 按 OEM 代码页读取脚本：路径里的用户名可能不是 ASCII，所以用 %USERPROFILE% 表示。
        if let Ok(home) = std::env::var("USERPROFILE") {
            if let Some(rest) = target.strip_prefix(&home) {
                target = format!("%USERPROFILE%{rest}");
            }
        }
        format!(
            "@echo off\r\nrem {MARKER}: starts the agy that Harness keeps up to date.\r\n\
             set \"{}=1\"\r\n\"{target}\" %*\r\n",
            crate::agy_profile::NO_SELF_UPDATE
        )
    } else {
        format!(
            "#!/bin/sh\n# {MARKER}: starts the agy that Harness keeps up to date.\n\
             {}=1 exec \"{target}\" \"$@\"\n",
            crate::agy_profile::NO_SELF_UPDATE
        )
    };
    std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    crate::tools::fetch::make_executable(&path)
}

/// Points an existing starter at the new version of agy.
pub(super) fn refresh_starter(places: &Places, owned: &Path) {
    let Some(agy) = places
        .agy
        .as_ref()
        .filter(|agy| is_starter(&starter_path(agy)))
    else {
        return;
    };
    if let Err(error) = write_starter(agy, owned) {
        tracing::warn!(%error, "the agy starter still points at the earlier version");
    }
}
