//! Puts one version of an owned agent into its own folder and makes it current once it has answered.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::state::{self, Owned, Saved};
use crate::acp::AcpConnection;

const ANSWER_TIMEOUT: Duration = Duration::from_secs(90);

/// Installs `version` of `program` below `root`: `fill` writes the files into the version's folder and returns
/// the executable, `check` starts it. Only when both succeed does the version become the current one; until then
/// (and after any failure) the earlier copy stays in use.
pub(super) async fn install<Fill, Check>(
    root: &Path,
    program: &str,
    version: &str,
    fill: impl FnOnce(PathBuf) -> Fill,
    check: impl FnOnce(PathBuf) -> Check,
) -> Result<Owned, String>
where
    Fill: std::future::Future<Output = Result<PathBuf, String>>,
    Check: std::future::Future<Output = Result<(), String>>,
{
    if super::version::parse(version).is_none() || version.contains(['/', '\\']) {
        return Err(format!("unexpected version `{version}`"));
    }
    let dir = root.join(program).join(version);
    clear(&dir)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let result = async {
        let exe = fill(dir.clone()).await?;
        check(exe.clone()).await?;
        let relative = exe
            .strip_prefix(root)
            .map_err(|_| format!("{} is outside the Harness folder", exe.display()))?;
        Ok(Owned {
            version: version.to_owned(),
            program: relative.to_path_buf(),
        })
    }
    .await;
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

fn clear(dir: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("cannot clear {}: {e}", dir.display()))
        }
        _ => Ok(()),
    }
}

/// Starts the program and waits for its answer to ACP `initialize`.
pub(crate) async fn answers(
    program: &Path,
    args: &[String],
    env: &[(String, String)],
) -> Result<(), String> {
    let env = crate::tools::with_path(env);
    let connection = AcpConnection::spawn(program, args, &env, 0, Box::new(|| {}))
        .map_err(|e| format!("the new version did not start: {e}"))?;
    let answer = tokio::time::timeout(ANSWER_TIMEOUT, connection.initialize()).await;
    connection.shutdown().await;
    match answer {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(format!("the new version did not start: {e}")),
        Err(_) => Err("the new version did not answer".to_owned()),
    }
}

/// Deletes every version of `program` except the current one. `false` when a file is still in use.
pub(super) fn sweep(root: &Path, program: &str, saved: &Saved) -> bool {
    let Some(owned) = saved.owned.get(program) else {
        return true;
    };
    let keep = root.join(program).join(&owned.version);
    let Ok(versions) = std::fs::read_dir(root.join(program)) else {
        return true;
    };
    let mut all = true;
    for path in versions.flatten().map(|entry| entry.path()) {
        if path == keep {
            continue;
        }
        if let Err(error) = std::fs::remove_dir_all(&path) {
            tracing::info!(%error, path = %path.display(), "old agent copy still in use");
            all = false;
        }
    }
    all
}

/// Records `owned` as the current copy of `program`.
pub(super) fn make_current(
    root: &Path,
    saved: &mut Saved,
    program: &str,
    owned: Owned,
) -> Result<(), String> {
    let mut next = saved.clone();
    next.owned.insert(program.to_owned(), owned);
    state::save(root, &next)?;
    state::publish(root, &next);
    *saved = next;
    Ok(())
}
