//! Agent logos of the registry (`icon` SVG URLs), kept in `<store>/icons/<id>.svg` so the Store tab shows them
//! without asking the network again. Only small SVG files are kept; a logo that cannot be fetched is skipped and
//! the card shows the agent's initial.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::registry::Agent;

const DIR: &str = "icons";
/// Registry logos are a few KB; anything bigger is not a logo.
const MAX_BYTES: usize = 64 * 1024;
/// All missing logos together, so a slow network does not hold up the listing.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

fn path(store_dir: &Path, id: &str) -> PathBuf {
    store_dir.join(DIR).join(format!("{id}.svg"))
}

/// The cached logo of `id`, when there is one.
pub(super) fn cached(store_dir: &Path, id: &str) -> Option<String> {
    let path = path(store_dir, id);
    path.is_file().then(|| path.to_string_lossy().into_owned())
}

/// Downloads the logos not cached yet (in parallel, within [`FETCH_TIMEOUT`]); failures are skipped.
pub(super) async fn fetch_missing(store_dir: &Path, agents: &[Agent]) {
    let missing: Vec<(String, String)> = agents
        .iter()
        .filter_map(|a| Some((a.id.clone(), a.icon.clone()?)))
        .filter(|(id, url)| url.starts_with("https://") && cached(store_dir, id).is_none())
        .collect();
    if missing.is_empty() {
        return;
    }
    let Ok(client) = crate::tools::fetch::client() else {
        return;
    };
    let _ = tokio::fs::create_dir_all(store_dir.join(DIR)).await;
    let mut jobs = tokio::task::JoinSet::new();
    for (id, url) in missing {
        let (client, dir) = (client.clone(), store_dir.to_path_buf());
        jobs.spawn(async move { fetch_one(&client, &dir, &id, &url).await });
    }
    let all = async { while jobs.join_next().await.is_some() {} };
    // Logos still loading after the timeout are dropped with the set; the next listing tries again.
    let _ = tokio::time::timeout(FETCH_TIMEOUT, all).await;
}

async fn fetch_one(client: &reqwest::Client, store_dir: &Path, id: &str, url: &str) {
    let Ok(response) = client.get(url).send().await else {
        return;
    };
    if !response.status().is_success() {
        return;
    }
    let Ok(bytes) = response.bytes().await else {
        return;
    };
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_lowercase();
    if bytes.len() > MAX_BYTES || !head.contains("<svg") {
        return;
    }
    let target = path(store_dir, id);
    let tmp = target.with_extension("svg.tmp");
    if tokio::fs::write(&tmp, &bytes).await.is_ok() {
        let _ = tokio::fs::rename(&tmp, &target).await;
    }
}
