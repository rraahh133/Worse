//! The JSON files with tokens and keys (`remote.json`, `gemini-web.json`, `relay.json`): replaced as a whole,
//! readable by the user only (0600 on Linux and macOS), and a write that failed is not forgotten.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::auth::now_ms;

/// A failed write is tried again after this long.
const RETRY_MS: u64 = 5_000;
/// Attempts to read a file another program holds open.
const READ_ATTEMPTS: u32 = 5;

/// Replaces `path` with `value` as JSON.
pub(crate) fn write<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    harness_fs::atomic_write(&path.to_string_lossy(), &json, Some(0o600)).map_err(io::Error::other)
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut attempt = 1;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound && attempt < READ_ATTEMPTS => {
                std::thread::sleep(Duration::from_millis(40));
                attempt += 1;
            }
            other => return other,
        }
    }
}

/// One such file and whether its last write failed.
pub(crate) struct PrivateFile {
    path: PathBuf,
    /// Unix ms from which a failed write should be tried again; 0 when the file is up to date.
    retry_at: AtomicU64,
}

impl PrivateFile {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            retry_at: AtomicU64::new(0),
        }
    }

    /// The stored value; the default when there is no file. A damaged file is set aside (`….corrupt-<ms>`), so the
    /// next write does not destroy what can still be saved by hand.
    pub(crate) fn load<T: DeserializeOwned + Default>(&self) -> T {
        let Ok(bytes) = read(&self.path) else {
            return T::default();
        };
        self.restrict();
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            let mut aside = self.path.clone().into_os_string();
            aside.push(format!(".corrupt-{}", now_ms()));
            let _ = std::fs::rename(&self.path, aside);
            T::default()
        })
    }

    /// Older versions wrote the file with the default permissions.
    #[cfg(unix)]
    fn restrict(&self) {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600));
    }

    #[cfg(not(unix))]
    #[allow(clippy::unused_self)]
    fn restrict(&self) {}

    pub(crate) fn save<T: Serialize>(&self, value: &T) -> io::Result<()> {
        let result = write(&self.path, value);
        let retry = if result.is_ok() {
            0
        } else {
            now_ms() + RETRY_MS
        };
        self.retry_at.store(retry, Ordering::Relaxed);
        result
    }

    /// The file on disk is older than what is in memory, and it is time to write it again.
    pub(crate) fn due(&self) -> bool {
        let at = self.retry_at.load(Ordering::Relaxed);
        at != 0 && now_ms() >= at
    }

    #[cfg(test)]
    pub(crate) fn retry_now(&self) {
        if self.retry_at.load(Ordering::Relaxed) != 0 {
            self.retry_at.store(1, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PrivateFile;

    fn dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("harness-private-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let dir = dir("corrupt");
        let path = dir.join("x.json");
        std::fs::write(&path, "{\"a\": 1").unwrap();
        let file = PrivateFile::new(path.clone());
        assert_eq!(file.load::<Vec<u8>>(), Vec::<u8>::new());
        assert!(!path.exists());
        let kept = std::fs::read_dir(&dir).unwrap().flatten().next().unwrap();
        assert!(kept.file_name().to_string_lossy().contains(".corrupt-"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_is_reported_and_becomes_due() {
        let dir = dir("failed");
        let path = dir.join("x.json");
        // 同名目录让写入失败。
        std::fs::create_dir_all(path.join("sub")).unwrap();
        let file = PrivateFile::new(path.clone());
        assert!(file.save(&vec![1]).is_err());
        assert!(!file.due());
        file.retry_now();
        assert!(file.due());
        std::fs::remove_dir_all(&path).unwrap();
        file.save(&vec![1]).unwrap();
        assert!(!file.due());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
