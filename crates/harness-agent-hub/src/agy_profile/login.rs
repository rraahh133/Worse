//! The login files of an agy profile, and keeping the old login safe while a new sign-in runs.

use std::path::{Path, PathBuf};

/// Names agy may give its login file; the second one comes with newer versions (antigravity-cli issue 2646).
const NAMES: [&str; 2] = ["antigravity-oauth-token", "antigravity-oauth-token-unified"];
const ASIDE: &str = ".before-sign-in";

fn folder(profile: &Path) -> PathBuf {
    profile.join(".gemini").join("antigravity-cli")
}

/// The login file of `profile`: the one that exists, else the usual name.
pub(super) fn file(profile: &Path) -> PathBuf {
    let folder = folder(profile);
    NAMES
        .iter()
        .map(|name| folder.join(name))
        .find(|path| path.is_file())
        .unwrap_or_else(|| folder.join(NAMES[0]))
}

/// Deletes every login file of `profile` (sign out).
pub(super) fn remove(profile: &Path) -> std::io::Result<()> {
    for name in NAMES {
        match std::fs::remove_file(folder(profile).join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// The old login, moved aside for a sign-in. Dropping it puts the login back, unless [`Aside::discard`] ran.
pub(super) struct Aside {
    profile: PathBuf,
    keep: bool,
}

impl Aside {
    pub(super) fn take(profile: &Path) -> std::io::Result<Self> {
        let aside = Self {
            profile: profile.to_path_buf(),
            keep: true,
        };
        for name in NAMES {
            let path = folder(profile).join(name);
            match std::fs::rename(&path, folder(profile).join(format!("{name}{ASIDE}"))) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(aside)
    }

    /// The new login works: the old one goes.
    pub(super) fn discard(mut self) {
        self.keep = false;
        for name in NAMES {
            let _ = std::fs::remove_file(folder(&self.profile).join(format!("{name}{ASIDE}")));
        }
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        if self.keep {
            restore(&self.profile);
        }
    }
}

/// Puts a login that was moved aside back (failed sign-in, or Harness ended during one).
pub(super) fn restore(profile: &Path) {
    for name in NAMES {
        let aside = folder(profile).join(format!("{name}{ASIDE}"));
        if !aside.is_file() {
            continue;
        }
        if let Err(error) = std::fs::rename(&aside, folder(profile).join(name)) {
            tracing::warn!(%error, "the earlier agy login was not put back");
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn profile(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("harness-agy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(folder(&dir)).unwrap();
        std::fs::write(folder(&dir).join(NAMES[0]), "old").unwrap();
        dir
    }

    #[test]
    fn a_failed_sign_in_keeps_the_old_login() {
        let dir = profile("failed");
        let aside = Aside::take(&dir).unwrap();
        assert!(!file(&dir).is_file());
        drop(aside);
        assert_eq!(std::fs::read_to_string(file(&dir)).unwrap(), "old");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_login_replaces_the_old_one_under_either_name() {
        let dir = profile("new");
        let aside = Aside::take(&dir).unwrap();
        std::fs::write(folder(&dir).join(NAMES[1]), "new").unwrap();
        aside.discard();
        restore(&dir);
        assert_eq!(std::fs::read_to_string(file(&dir)).unwrap(), "new");
        remove(&dir).unwrap();
        assert!(!file(&dir).is_file());
        remove(&dir).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
