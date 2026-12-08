//! ACP Registry index: fetch, cache (`<store>/registry.json`) and parse, plus the install plan for this machine.

use std::collections::BTreeMap;
use std::path::Path;

use harness_core_api::StoreKind;
use serde::{Deserialize, Serialize};

use crate::tools::fetch;

pub(super) const DEFAULT_URL: &str =
    "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
/// Overrides the registry URL (tests, mirrors).
const ENV_URL: &str = "HARNESS_AGENT_STORE_URL";
const CACHE_FILE: &str = "registry.json";
/// A cached index younger than this is used without asking the network.
const FRESH_MS: i64 = 60 * 60 * 1000;
const ID_MAX: usize = 64;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub(super) struct Index {
    #[serde(default)]
    pub(super) agents: Vec<Agent>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(super) struct Agent {
    pub(super) id: String,
    pub(super) name: String,
    #[serde(default)]
    pub(super) version: String,
    #[serde(default)]
    pub(super) description: String,
    pub(super) repository: Option<String>,
    pub(super) website: Option<String>,
    #[serde(default)]
    pub(super) authors: Vec<String>,
    pub(super) license: Option<String>,
    pub(super) icon: Option<String>,
    #[serde(default)]
    pub(super) distribution: Distribution,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub(super) struct Distribution {
    pub(super) binary: Option<BTreeMap<String, Binary>>,
    pub(super) npx: Option<Package>,
    pub(super) uvx: Option<Package>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(super) struct Binary {
    pub(super) archive: String,
    pub(super) sha256: Option<String>,
    pub(super) cmd: String,
    #[serde(default)]
    pub(super) args: Vec<String>,
    #[serde(default)]
    pub(super) env: BTreeMap<String, String>,
}

/// The field names follow the registry format.
#[allow(clippy::struct_field_names)]
#[derive(Debug, Clone, Deserialize, Serialize)]
pub(super) struct Package {
    pub(super) package: String,
    #[serde(default)]
    pub(super) args: Vec<String>,
    #[serde(default)]
    pub(super) env: BTreeMap<String, String>,
}

/// What Harness would install for an agent on this machine.
#[derive(Debug, Clone)]
pub(super) enum Plan {
    Binary(Binary),
    Npx(Package),
    Uvx(Package),
}

impl Plan {
    pub(super) fn kind(&self) -> StoreKind {
        match self {
            Self::Binary(_) => StoreKind::Binary,
            Self::Npx(_) => StoreKind::Npx,
            Self::Uvx(_) => StoreKind::Uvx,
        }
    }

    pub(super) fn host(&self) -> Option<String> {
        match self {
            Self::Binary(b) => host_of(&b.archive),
            Self::Npx(_) => Some("registry.npmjs.org".to_owned()),
            Self::Uvx(_) => Some("pypi.org".to_owned()),
        }
    }
}

/// Registry platform key of this machine (`windows-x86_64`, `linux-aarch64-musl`, …).
pub(super) fn platform() -> String {
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x86_64"
    };
    let musl = if os == "linux" && crate::tools::musl() {
        "-musl"
    } else {
        ""
    };
    format!("{os}-{arch}{musl}")
}

/// Binary for `platform` first, then npm, then uv (only when `uvx` is found).
pub(super) fn plan(agent: &Agent, platform: &str, have_uvx: bool) -> Result<Plan, String> {
    if let Some(binary) = agent
        .distribution
        .binary
        .as_ref()
        .and_then(|b| b.get(platform))
    {
        return match archive_kind(&binary.archive) {
            ArchiveKind::Unsupported => {
                Err("its download format (.tar.bz2) is not supported yet".into())
            }
            _ => Ok(Plan::Binary(binary.clone())),
        };
    }
    if let Some(npx) = &agent.distribution.npx {
        return Ok(Plan::Npx(npx.clone()));
    }
    if let Some(uvx) = &agent.distribution.uvx {
        return if have_uvx {
            Ok(Plan::Uvx(uvx.clone()))
        } else {
            Err("needs uv (https://docs.astral.sh/uv/); install it and refresh".into())
        };
    }
    if agent.distribution.binary.is_some() {
        Err(format!("no build for {platform}"))
    } else {
        Err("no distribution Harness can install".into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ArchiveKind {
    Zip,
    TarGz,
    Unsupported,
    /// The download is the executable itself.
    Raw,
}

// The path is lowercased first.
#[allow(clippy::case_sensitive_file_extension_comparisons)]
pub(super) fn archive_kind(url: &str) -> ArchiveKind {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    if path.ends_with(".zip") {
        ArchiveKind::Zip
    } else if path.ends_with(".tar.gz") || path.ends_with(".tgz") {
        ArchiveKind::TarGz
    } else if path.ends_with(".tar.bz2") || path.ends_with(".tbz2") {
        ArchiveKind::Unsupported
    } else {
        ArchiveKind::Raw
    }
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty()).then(|| host.to_owned())
}

/// Registry ids become folder names and agent ids: lowercase ASCII letters, digits, `.`, `_`, `-`.
pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= ID_MAX
        && !id.starts_with('.')
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Cache {
    fetched_at: i64,
    index: Index,
}

/// The index (cached when fresh, unless `refresh`), its fetch time, and the fetch error when the cache had to
/// stand in. Entries with unusable ids are dropped.
pub(super) async fn load(store_dir: &Path, refresh: bool) -> (Index, Option<i64>, Option<String>) {
    let path = store_dir.join(CACHE_FILE);
    let cached: Option<Cache> = tokio::fs::read(&path)
        .await
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let now = crate::util::now_ms();
    if let Some(cache) = &cached {
        if !refresh && now - cache.fetched_at < FRESH_MS {
            return (clean(cache.index.clone()), Some(cache.fetched_at), None);
        }
    }
    match fetch_index().await {
        Ok(index) => {
            let cache = Cache {
                fetched_at: now,
                index,
            };
            if let Ok(bytes) = serde_json::to_vec(&cache) {
                let _ = tokio::fs::create_dir_all(store_dir).await;
                let tmp = store_dir.join(format!("{CACHE_FILE}.tmp"));
                if tokio::fs::write(&tmp, bytes).await.is_ok() {
                    let _ = tokio::fs::rename(&tmp, &path).await;
                }
            }
            (clean(cache.index), Some(now), None)
        }
        Err(error) => match cached {
            Some(cache) => (clean(cache.index), Some(cache.fetched_at), Some(error)),
            None => (Index::default(), None, Some(error)),
        },
    }
}

async fn fetch_index() -> Result<Index, String> {
    let url = std::env::var(ENV_URL)
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_URL.to_owned());
    let client = fetch::client()?;
    let text = fetch::text(&client, &url).await?;
    serde_json::from_str(&text).map_err(|e| format!("the agent registry is not readable: {e}"))
}

fn clean(mut index: Index) -> Index {
    index.agents.retain(|a| valid_id(&a.id));
    index
}
