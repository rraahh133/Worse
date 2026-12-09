//! Nightly channel (`updates.previewChannel`): the rolling GitHub prerelease `nightly`, refreshed from the
//! maintainer's own Windows release builds by `scripts/publish-nightly.mjs`. `nightly.json` names the build by
//! the sha256 of its exe; a different hash than the running build means a new build. The download is checked
//! against the manifest before anything is replaced.

use std::io::Read;
use std::path::Path;

use serde::Deserialize;
use sha2::{Digest, Sha256};

const MANIFEST_URL: &str =
    "https://github.com/rraahh133/Worse/releases/download/nightly/nightly.json";
const ASSET: &str = "Worse-Harness-nightly-windows-x64.zip";
const MEMBER: &str = "Worse-Harness.exe";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    version: String,
    /// sha256 of the exe inside the zip (the build id).
    sha256: String,
    /// sha256 of the zip itself.
    zip_sha256: String,
    #[serde(default)]
    commit: String,
}

fn hex(digest: &[u8]) -> String {
    use std::fmt::Write;
    digest.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

pub(super) fn sha256_bytes(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

pub(super) fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let read = file
            .read(&mut buf)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Moves the running installed exe aside to `<exe>.old` (Windows lets a running exe be renamed, not
/// overwritten); `cleanup_replaced_exe` deletes it on the next start. Portable installs run from a shadow copy,
/// so their exe is free.
pub(super) fn free_running_exe(target: &Path) -> Result<Option<std::path::PathBuf>, String> {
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

async fn hash(path: std::path::PathBuf) -> Result<String, String> {
    tokio::task::spawn_blocking(move || sha256_file(&path))
        .await
        .map_err(|e| format!("hash: {e}"))?
}

/// Installs the newest nightly over `target` when it differs from the running build; `true` when a restart
/// would start a new build.
pub(super) async fn check(target: &Path) -> Result<bool, String> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Ok(false);
    }
    let client = super::http()?;
    let Some(bytes) = super::fetch(&client, MANIFEST_URL).await? else {
        return Ok(false);
    };
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|e| format!("nightly.json: {e}"))?;
    // 不降级：夜间版的版本号比当前低（稳定版已更新）时不安装。
    if super::is_newer(env!("CARGO_PKG_VERSION"), &manifest.version) {
        return Ok(false);
    }
    let build = manifest.sha256.to_ascii_lowercase();
    // 正在运行的构建：影子副本或安装版本身的 exe；与 nightly 相同就无需更新。
    let running = std::env::current_exe().map_err(|e| format!("current exe: {e}"))?;
    if hash(running).await? == build {
        return Ok(false);
    }
    // 已下载并替换过、只等重启。
    if hash(target.to_path_buf()).await? == build {
        super::remember(target);
        return Ok(true);
    }
    let url = format!("https://github.com/rraahh133/Worse/releases/download/nightly/{ASSET}");
    let Some(zip) = super::fetch(&client, &url).await? else {
        return Ok(false);
    };
    if sha256_bytes(&zip) != manifest.zip_sha256.to_ascii_lowercase() {
        return Err(format!(
            "nightly {} download does not match nightly.json",
            manifest.commit
        ));
    }
    let target = target.to_path_buf();
    tokio::task::spawn_blocking(move || {
        super::install(&zip, ASSET, MEMBER, &target, &format!("nightly-{build}"))
    })
    .await
    .map_err(|e| format!("install: {e}"))??;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_is_lowercase_hex() {
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn manifest_parses() {
        let Ok(m) = serde_json::from_str::<Manifest>(
            r#"{"version":"0.1.18","sha256":"AB","zipSha256":"cd","commit":"a0927dc","built":"x"}"#,
        ) else {
            panic!("manifest did not parse");
        };
        assert_eq!(m.version, "0.1.18");
        assert_eq!(m.zip_sha256, "cd");
    }
}
