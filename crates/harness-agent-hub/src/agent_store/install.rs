//! Installs a store agent into `<store>/bin/<id>` (binary) or `<store>/npm/<id>` (npm), or records a `uvx` launch.

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use harness_core_api::StoreSource;

use super::installed::Record;
use super::registry::{archive_kind, Agent, ArchiveKind, Binary, Package, Plan};
use crate::tools::fetch::{self, Progress};

const NPM_TIMEOUT: Duration = Duration::from_secs(600);
const ERROR_LINES: usize = 6;

pub(super) async fn install(
    store_dir: &Path,
    agent: &Agent,
    plan: Plan,
    progress: Progress<'_>,
) -> Result<Record, String> {
    let kind = plan.kind();
    let (program, args, env, dir) = match plan {
        Plan::Binary(binary) => binary_install(store_dir, agent, binary, progress).await?,
        Plan::Npx(package) => npm_install(store_dir, &agent.id, package, progress).await?,
        Plan::Uvx(package) => {
            let uvx = crate::agents::resolve_program("uvx").ok_or("uvx was not found on PATH")?;
            let mut args = vec![package.package];
            args.extend(package.args);
            (uvx, args, package.env, None)
        }
    };
    Ok(Record {
        id: agent.id.clone(),
        name: agent.name.clone(),
        version: agent.version.clone(),
        kind: Some(kind),
        source: StoreSource::Registry,
        program: program.to_string_lossy().into_owned(),
        args,
        env,
        failover: false,
        installed_at: crate::util::now_ms(),
        dir,
    })
}

type Launch = (
    PathBuf,
    Vec<String>,
    std::collections::BTreeMap<String, String>,
    Option<String>,
);

async fn binary_install(
    store_dir: &Path,
    agent: &Agent,
    binary: Binary,
    progress: Progress<'_>,
) -> Result<Launch, String> {
    let cmd = cmd_path(&binary.cmd).ok_or_else(|| format!("bad command `{}`", binary.cmd))?;
    let client = fetch::client()?;
    let bytes = fetch::bytes(&client, &binary.archive, &agent.name, progress).await?;
    if let Some(expected) = binary.sha256.as_deref().filter(|s| !s.trim().is_empty()) {
        progress("Checking the download".to_owned());
        fetch::verify(&agent.name, &fetch::sha256_hex(&bytes), expected)?;
    }
    progress("Unpacking".to_owned());
    let root = store_dir.join("bin");
    let id = agent.id.clone();
    let kind = archive_kind(&binary.archive);
    let rel = cmd.clone();
    let target = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&root)
            .map_err(|e| format!("cannot create {}: {e}", root.display()))?;
        fetch::place(&root, &id, |dir| unpack(&bytes, kind, dir, &rel))
    })
    .await
    .map_err(|e| format!("unpack task failed: {e}"))??;
    let exe = target.join(&cmd);
    if !exe.is_file() {
        return Err(format!("the download has no {}", binary.cmd));
    }
    fetch::make_executable(&exe)?;
    Ok((
        exe,
        binary.args,
        binary.env,
        Some(format!("bin/{}", agent.id)),
    ))
}

fn unpack(bytes: &[u8], kind: ArchiveKind, dir: &Path, cmd: &Path) -> Result<(), String> {
    let keep = |p: &Path| Some(p.to_path_buf());
    match kind {
        ArchiveKind::Zip => fetch::unzip(bytes, dir, &keep).map(drop),
        ArchiveKind::TarGz => fetch::untar_gz(bytes, dir, &keep).map(drop),
        ArchiveKind::Raw => {
            let exe = dir.join(cmd);
            if let Some(parent) = exe.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
            }
            std::fs::write(&exe, bytes).map_err(|e| format!("cannot write {}: {e}", exe.display()))
        }
        ArchiveKind::Unsupported => Err("unsupported archive format".to_owned()),
    }
}

/// `./bin\tool.exe` → `bin/tool.exe`; `None` for anything that leaves the folder.
pub(super) fn cmd_path(cmd: &str) -> Option<PathBuf> {
    let normal = cmd.trim().replace('\\', "/");
    let mut out = PathBuf::new();
    for part in Path::new(&normal).components() {
        match part {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// `@scope/name@1.2.3` → `@scope/name`; `name@1.2.3` → `name`.
pub(super) fn package_name(spec: &str) -> &str {
    let from = usize::from(spec.starts_with('@'));
    match spec[from..].find('@') {
        Some(i) => &spec[..from + i],
        None => spec,
    }
}

async fn npm_install(
    store_dir: &Path,
    id: &str,
    package: Package,
    progress: Progress<'_>,
) -> Result<Launch, String> {
    let npm = if let Some(npm) = crate::setup::npm_command() {
        npm
    } else {
        crate::tools::download_node(progress).await?;
        crate::tools::harness_npm().ok_or("npm is not available")?
    };
    let dir = store_dir.join("npm").join(id);
    let io = |e: std::io::Error| format!("{}: {e}", dir.display());
    tokio::fs::create_dir_all(&dir).await.map_err(io)?;
    // 固定 package.json，防止 npm 向上查找到用户自己的项目。
    tokio::fs::write(dir.join("package.json"), b"{\"private\":true}\n")
        .await
        .map_err(io)?;
    progress(format!("Installing {} with npm", package.package));
    let prefix = dir.to_string_lossy().into_owned();
    let args = [
        "install",
        "--prefix",
        prefix.as_str(),
        "--no-audit",
        "--no-fund",
        "--omit=dev",
        package.package.as_str(),
    ];
    let output = tokio::time::timeout(NPM_TIMEOUT, crate::setup::npm(&npm, &args).output())
        .await
        .map_err(|_| "npm install timed out".to_owned())?
        .map_err(|e| format!("cannot run npm: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = err.lines().rev().take(ERROR_LINES).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        return Err(format!("npm install failed:\n{}", tail.join("\n")));
    }
    let name = package_name(&package.package);
    let bin = bin_name(
        &dir.join("node_modules").join(name).join("package.json"),
        name,
    )
    .await?;
    let file = if cfg!(windows) {
        format!("{bin}.cmd")
    } else {
        bin
    };
    let exe = dir.join("node_modules").join(".bin").join(file);
    if !exe.is_file() {
        return Err(format!("{name} installed no launcher ({})", exe.display()));
    }
    Ok((exe, package.args, package.env, Some(format!("npm/{id}"))))
}

/// The package's executable: `bin` as a string is the unscoped name; as a map, the entry named like the
/// package, else the only (or first) entry.
async fn bin_name(manifest: &Path, name: &str) -> Result<String, String> {
    let bytes = tokio::fs::read(manifest)
        .await
        .map_err(|e| format!("{}: {e}", manifest.display()))?;
    let json: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let unscoped = name.rsplit('/').next().unwrap_or(name);
    match json.get("bin") {
        Some(serde_json::Value::String(_)) => Ok(unscoped.to_owned()),
        Some(serde_json::Value::Object(map)) if map.contains_key(unscoped) => {
            Ok(unscoped.to_owned())
        }
        Some(serde_json::Value::Object(map)) => map
            .keys()
            .next()
            .cloned()
            .ok_or_else(|| format!("{name} has no executable")),
        _ => Err(format!("{name} has no executable")),
    }
}

/// Deletes the agent's folder (`dir` must stay inside the store).
pub(super) async fn remove_files(store_dir: &Path, dir: Option<&str>) -> Result<(), String> {
    let Some(rel) = dir.and_then(cmd_path) else {
        return Ok(());
    };
    let path = store_dir.join(rel);
    match tokio::fs::remove_dir_all(&path).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!(
            "cannot remove {} (is the agent still running?): {e}",
            path.display()
        )),
    }
}
