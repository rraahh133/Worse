//! The one list of files that hold secrets. The config writers (`harness_settings::fsx`), the phone's file route,
//! and the web AI apps' file tools and command guard all use it, so they cannot disagree.

use std::path::{Component, Path};

/// Logins of agent CLIs and generic credential files.
const CREDENTIAL_FILES: &[&str] = &[
    ".credentials.json",
    "credentials.json",
    "auth.json",
    "oauth_creds.json",
    "google_accounts.json",
];
/// Harness's own tokens and keys, and the token files of common tools.
const TOKEN_FILES: &[&str] = &[
    "providers.json",
    "remote.json",
    "relay.json",
    "accounts.json",
    "agy_accounts.json",
    "gemini-web.json",
    "decision.json",
    "credentials",
    ".npmrc",
    ".netrc",
    "_netrc",
    ".pypirc",
    ".git-credentials",
    ".pgpass",
];
/// Folders of keys and cloud logins.
const DIRS: &[&str] = &[".ssh", ".aws", ".gnupg", ".azure", ".kube", ".docker"];
const KEY_EXTENSIONS: &[&str] = &["pem", "key", "p12", "pfx", "keystore", "jks", "kdbx", "ppk"];
const SSH_KEYS: &[&str] = &["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
/// `.env` files that are templates without values.
const ENV_TEMPLATES: &[&str] = &[".env.example", ".env.sample", ".env.template"];

fn lower(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn extension(name: &str) -> &str {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
}

/// A credential file by name: agent logins, `*.key`, `*.pem`, `.env` and `.env.*`. Harness's config writers never
/// open these.
#[must_use]
pub fn is_credential(path: &Path) -> bool {
    let name = lower(path);
    CREDENTIAL_FILES.contains(&name.as_str())
        || matches!(extension(&name), "key" | "pem")
        || name == ".env"
        || name.starts_with(".env.")
}

/// True when the file must never leave the computer: a credential, a token file, a key, or anything inside a folder of
/// keys. `.env.example` and the like are allowed.
#[must_use]
pub fn is_secret(path: &Path) -> bool {
    let name = lower(path);
    if ENV_TEMPLATES.contains(&name.as_str()) {
        return false;
    }
    is_credential(path)
        || TOKEN_FILES.contains(&name.as_str())
        || KEY_EXTENSIONS.contains(&extension(&name))
        || (SSH_KEYS.iter().any(|key| name.starts_with(key)) && extension(&name) != "pub")
        || in_dir(path, DIRS)
}

/// True when `path` is inside a folder named `.git` (its config can hold tokens, its hooks run programs).
#[must_use]
pub fn in_git_dir(path: &Path) -> bool {
    in_dir(path, &[".git"])
}

fn in_dir(path: &Path, dirs: &[&str]) -> bool {
    path.components().any(|part| match part {
        Component::Normal(name) => {
            dirs.contains(&name.to_string_lossy().to_ascii_lowercase().as_str())
        }
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_recognised_by_name_and_folder() {
        for path in [
            ".env",
            "a/.env.local",
            "Auth.json",
            "x/.credentials.json",
            "providers.json",
            "remote.json",
            "relay.json",
            "home/.ssh/config",
            "keys/id_ed25519",
            "cert.PEM",
            "app.keystore",
            ".npmrc",
        ] {
            assert!(is_secret(Path::new(path)), "{path}");
        }
        for path in [
            ".env.example",
            "src/main.rs",
            "key",
            "keyboard.rs",
            "id_rsa.pub",
            "package.json",
            "environment.ts",
            ".github/workflows/ci.yml",
        ] {
            assert!(!is_secret(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn config_writers_keep_the_narrow_list() {
        assert!(is_credential(Path::new("x/auth.json")));
        assert!(!is_credential(Path::new("x/providers.json")));
        assert!(in_git_dir(Path::new("a/.git/hooks/pre-commit")));
        assert!(!in_git_dir(Path::new("a/.gitignore")));
    }
}
