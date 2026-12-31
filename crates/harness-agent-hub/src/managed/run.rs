//! The daily check, installing new versions and removing the copies they replace.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

use harness_core_api::agent_store::AgentUpdates;
use harness_core_api::{AgentId, AgentStoreOp, EventKind};

use super::{announce, install, old, outdated, snapshot, targets, Kind, Note, Target};
use crate::agents::AgentSpec;
use crate::hub::{Hub, HubCtx};
use crate::setup::{npm_command, npm_output, InstallSlot, KnownCli};
use crate::tools::fetch::{self, Progress};

/// `0` turns the daily check off (gates: nothing is downloaded behind their back).
const ENV_UPDATES: &str = "HARNESS_AGENT_UPDATES";
const FIRST_DELAY: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(600);
const CHECK_EVERY_SECS: i64 = 24 * 60 * 60;
/// How often an update looks whether the last turn on the earlier version is over.
const IDLE_POLL: Duration = Duration::from_secs(3);

/// Runs an update operation of the settings page. It answers at once; the work goes on in the background.
pub(crate) async fn run(hub: &Hub, op: AgentStoreOp) -> AgentUpdates {
    let ctx = &hub.ctx;
    if let Some(hub) = hub.me.upgrade() {
        match op {
            AgentStoreOp::CheckUpdates => drop(tokio::spawn(async move { daily(&hub.ctx).await })),
            AgentStoreOp::Update { id } => {
                drop(tokio::spawn(async move { update_asked(&hub, id).await }));
            }
            AgentStoreOp::RemoveOldCopies => {
                ctx.managed.save(|saved| saved.remove_old = true);
                drop(tokio::spawn(async move { tidy(&hub.ctx).await }));
            }
            _ => {
                let old = ctx.managed.find_old();
                ctx.managed.with(|book| book.old = old);
            }
        }
    }
    snapshot(ctx).await
}

/// Keeps the agents current while the hub runs: a first check a minute after start, then one per day, and only
/// while automatic updates are on. A check that could not reach a source is repeated at the next tick.
pub(crate) async fn track(hub: Weak<Hub>) {
    if std::env::var(ENV_UPDATES).is_ok_and(|v| v == "0") {
        return;
    }
    tokio::time::sleep(FIRST_DELAY).await;
    loop {
        let Some(hub) = hub.upgrade() else {
            return;
        };
        let last = hub.ctx.managed.with(|book| book.saved.last_check);
        if hub.ctx.config.auto_update.on() && is_due(last, crate::util::now_secs()) {
            daily(&hub.ctx).await;
        }
        drop(hub);
        tokio::time::sleep(TICK).await;
    }
}

/// Never checked, the last check is a day old, or the clock went back.
pub(super) fn is_due(last_check: i64, now: i64) -> bool {
    last_check <= 0 || now < last_check || now - last_check >= CHECK_EVERY_SECS
}

/// Checks every source and, with automatic updates on, installs what is new.
async fn daily(ctx: &Arc<HubCtx>) {
    let Ok(_one) = ctx.managed.check.try_lock() else {
        return;
    };
    check(ctx).await;
    if ctx.config.auto_update.on() {
        for target in targets(ctx).await {
            let latest = ctx
                .managed
                .with(|book| book.saved.latest.get(target.id.as_str()).cloned());
            if target.present
                && outdated(&target, latest.as_ref())
                && !ctx.config.disabled_agents.contains(&target.id)
            {
                update(ctx, &target).await;
            }
        }
    }
    tidy(ctx).await;
}

async fn check(ctx: &Arc<HubCtx>) {
    ctx.managed.with(|book| {
        book.checking = true;
        book.error = None;
        // 上次的失败原因在重新检查后不再成立。
        book.notes
            .retain(|_, note| !matches!(note, Note::Failed(_)));
    });
    announce(ctx).await;
    let list = targets(ctx).await;
    let mut found: Vec<(String, String)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for target in list.iter().filter(|t| t.present) {
        if let Kind::Owned(known, _) = &target.kind {
            match newest(known).await {
                Ok(version) => found.push((target.id.to_string(), version)),
                Err(error) => errors.push(format!("{}: {error}", target.name)),
            }
        }
    }
    if list.iter().any(|t| matches!(t.kind, Kind::Store)) {
        let (versions, error) = crate::agent_store::newest(&ctx.config.home).await;
        found.extend(versions);
        errors.extend(error.map(|e| format!("Agent store: {e}")));
    }
    for error in &errors {
        tracing::warn!(%error, "agent update check");
    }
    let complete = errors.is_empty();
    ctx.managed.save(|saved| {
        saved.latest.extend(found);
        if complete {
            saved.last_check = crate::util::now_secs();
        }
    });
    let old = ctx.managed.find_old();
    ctx.managed.with(|book| {
        book.checking = false;
        book.error = (!complete).then(|| errors.join("\n"));
        book.old = old;
    });
    announce(ctx).await;
}

/// Newest released version of an agent Harness can own.
async fn newest(known: &KnownCli) -> Result<String, String> {
    let Some(package) = known.package else {
        return Ok(crate::tools::agy_release().await?.version);
    };
    // 修复：`npm ls -g` 指向不存在的前缀时返回的是错误对象，却被当成“什么都没装”；
    // 现在不再列出全局包，npm 失败就是失败，会显示在页面上。
    let Some(npm) = npm_command() else {
        let url = format!("https://registry.npmjs.org/{package}/latest");
        let json = fetch::json(&fetch::client()?, &url).await?;
        return json["version"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("npm has no version of {package}"));
    };
    let text = npm_output(&npm, &["view", package, "version"]).await?;
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("npm has no version of {package}"))
}

/// Installs the newest release of `known` as the owned copy, unless that is already there. Returns the version.
pub(crate) async fn install_newest(
    ctx: &Arc<HubCtx>,
    known: &KnownCli,
    spec: &AgentSpec,
    progress: Progress<'_>,
) -> Result<String, String> {
    let _slot = InstallSlot::take(known.program)
        .ok_or_else(|| format!("{} is already being installed", spec.display_name))?;
    let managed = &ctx.managed;
    let release = match known.package {
        Some(_) => None,
        None => Some(crate::tools::agy_release().await?),
    };
    let version = match &release {
        Some(release) => release.version.clone(),
        None => newest(known).await?,
    };
    managed.save(|saved| {
        saved.latest.insert(spec.id.to_string(), version.clone());
    });
    let current = managed.with(|book| book.saved.owned.get(known.program).cloned());
    if current.is_some_and(|c| c.version == version) {
        return Ok(version);
    }
    let fill = |dir: PathBuf| {
        let (release, version) = (&release, &version);
        async move {
            match (release, known.package) {
                (Some(release), _) => crate::tools::agy_into(&dir, release, progress).await,
                (None, Some(package)) => {
                    let spec = format!("{package}@{version}");
                    crate::agent_store::npm_into(&dir, &spec, progress).await
                }
                (None, None) => Err(format!("Harness cannot install {}", known.program)),
            }
        }
    };
    let start = |exe: PathBuf| async move {
        progress("Checking that it starts".to_owned());
        if release_is_agy(known) {
            // agy 会改写登录文件：试启动用一个空的 profile，不碰用户的登录。
            let home = exe.with_file_name("check");
            let env = crate::agy_profile::env(&home, "start");
            let result = std::fs::create_dir_all(crate::agy_profile::dir(&home, "start"))
                .map_err(|e| e.to_string());
            let result = match result {
                Ok(()) => install::answers(&exe, &spec.args, &env).await,
                Err(error) => Err(error),
            };
            let _ = std::fs::remove_dir_all(&home);
            result
        } else {
            install::answers(&exe, &spec.args, &spec.env).await
        }
    };
    let owned = install::install(&managed.root, known.program, &version, fill, start).await?;
    managed
        .with(|book| install::make_current(&managed.root, &mut book.saved, known.program, owned))?;
    tracing::info!(program = known.program, %version, "agent updated");
    Ok(version)
}

fn release_is_agy(known: &KnownCli) -> bool {
    known.program == "agy"
}

/// `Update` of the settings page: one agent, or all that are outdated.
async fn update_asked(hub: &Arc<Hub>, id: Option<AgentId>) {
    let ctx = &hub.ctx;
    for target in targets(ctx).await {
        let latest = ctx
            .managed
            .with(|book| book.saved.latest.get(target.id.as_str()).cloned());
        let wanted = match &id {
            Some(id) => *id == target.id,
            None => target.present && outdated(&target, latest.as_ref()),
        };
        if !wanted {
            continue;
        }
        if target.present {
            update(ctx, &target).await;
        } else {
            // 还没有装：和首次设置同一条路径（需要时连 CLI 一起下载）。
            note(ctx, &target.id, Some(Note::Working("Installing".into()))).await;
            let result = match hub.do_install_adapter(target.id.clone()).await {
                Ok(result) if result.ok => Ok(()),
                Ok(result) => Err(result.message),
                Err(error) => Err(error.to_string()),
            };
            finish(ctx, &target.id, result).await;
        }
    }
    tidy(ctx).await;
}

async fn note(ctx: &HubCtx, id: &AgentId, note: Option<Note>) {
    ctx.managed.with(|book| match note {
        Some(note) => drop(book.notes.insert(id.clone(), note)),
        None => drop(book.notes.remove(id)),
    });
    announce(ctx).await;
}

async fn finish(ctx: &HubCtx, id: &AgentId, result: Result<(), String>) {
    if let Err(error) = &result {
        tracing::warn!(agent = %id, %error, "agent update failed");
    }
    note(ctx, id, result.err().map(Note::Failed)).await;
    ctx.events.emit(None, EventKind::AgentsChanged);
}

/// Installs the newest version of one agent that is on this computer.
async fn update(ctx: &Arc<HubCtx>, target: &Target) {
    let id = &target.id;
    note(ctx, id, Some(Note::Working("Downloading".into()))).await;
    let shown = Arc::clone(ctx);
    let owner = id.clone();
    let progress = move |line: String| {
        shown
            .managed
            .with(|book| book.notes.insert(owner.clone(), Note::Working(line)));
        let ctx = Arc::clone(&shown);
        tokio::spawn(async move { announce(&ctx).await });
    };
    let result = match &target.kind {
        Kind::Owned(known, spec) => match install_newest(ctx, known, spec, &progress).await {
            Ok(_) => {
                settle(ctx, id, known);
                return;
            }
            Err(error) => Err(error),
        },
        Kind::Store => {
            crate::agent_store::update(ctx, id.as_str(), &progress, |old| {
                let ctx = Arc::clone(ctx);
                let id = id.clone();
                async move { wait_idle(&ctx, &id, |program| program == old).await }
            })
            .await
        }
        Kind::Manual => return note(ctx, id, None).await,
    };
    finish(ctx, id, result).await;
}

/// Waits in the background until the earlier version runs no more turns, then removes it.
fn settle(ctx: &Arc<HubCtx>, id: &AgentId, known: &'static KnownCli) {
    let ctx = Arc::clone(ctx);
    let id = id.clone();
    tokio::spawn(async move {
        wait_idle(&ctx, &id, |program| is_earlier(known, program)).await;
        finish(&ctx, &id, Ok(())).await;
        tidy(&ctx).await;
    });
}

/// Whether `program` is a copy of `known` other than the current one.
fn is_earlier(known: &KnownCli, program: &Path) -> bool {
    crate::setup::known_cli(&program.to_string_lossy()).is_some_and(|k| k.program == known.program)
        && super::program(known.program).is_some_and(|current| current != program)
}

/// Stops the idle processes `old` names and waits for the busy ones to end their turns.
async fn wait_idle(ctx: &Arc<HubCtx>, id: &AgentId, old: impl Fn(&Path) -> bool) {
    let mut told = false;
    while ctx.pool.retire(&old).await > 0 && !ctx.pool.is_shutting_down() {
        if !told {
            told = true;
            note(ctx, id, Some(Note::Waiting)).await;
        }
        tokio::time::sleep(IDLE_POLL).await;
    }
}

/// Removes what an owned copy has replaced: its earlier versions, the copies of earlier Harness versions and,
/// once the user agreed, the installs outside Harness. What is still in use is tried again at the next check.
async fn tidy(ctx: &Arc<HubCtx>) {
    let managed = &ctx.managed;
    let saved = managed.with(|book| book.saved.clone());
    let places = managed.places();
    let mut error = None;
    for known in crate::setup::KNOWN_CLIS {
        let Some(owned) =
            super::program(known.program).filter(|_| saved.owned.contains_key(known.program))
        else {
            continue;
        };
        if ctx.pool.retire(|program| is_earlier(known, program)).await > 0 {
            continue;
        }
        if known.program == "agy" {
            old::refresh_starter(&places, &owned);
        }
        install::sweep(&managed.root, known.program, &saved);
        for copy in old::find(known, &places) {
            if !copy.ours && !saved.remove_old {
                continue;
            }
            match old::remove(&copy, &owned).await {
                Ok(()) => {
                    tracing::info!(place = %copy.place().display(), "old agent copy removed");
                }
                Err(why) => {
                    tracing::warn!(error = %why, "old agent copy not removed");
                    if !copy.ours {
                        error = Some(why);
                    }
                }
            }
        }
    }
    let old = managed.find_old();
    managed.with(|book| {
        book.old = old;
        book.old_error = error;
    });
    announce(ctx).await;
}
