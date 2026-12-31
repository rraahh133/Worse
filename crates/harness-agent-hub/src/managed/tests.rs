#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use harness_core_api::agent_store::{AgentUpdateState, AgentUpdates};
use harness_core_api::{AgentId, AgentStoreOp};

use super::old::{find, remove, Places, What};
use super::state::{load, publish, save, Owned, Saved};
use super::version::{is_newer, outdated, parse};
use super::{install, old, run, KNOWN_CLIS};
use crate::setup::KnownCli;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("harness-managed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, path: &str, text: &str) -> PathBuf {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn known(program: &str) -> &'static KnownCli {
    KNOWN_CLIS.iter().find(|k| k.program == program).unwrap()
}

#[test]
fn versions_compare_by_number() {
    assert_eq!(parse(" v1.2.3-beta.4"), Some(vec![1, 2, 3]));
    assert_eq!(parse("latest"), None);
    assert_eq!(parse(""), None);
    assert!(is_newer(&[1, 10, 0], &[1, 9, 9]));
    assert!(!is_newer(&[1, 2], &[1, 2, 0]));
    assert!(outdated("0.109.0", "0.120.1"));
    assert!(!outdated("0.120.1", "0.109.0"));
    assert!(outdated("unknown", "1.0"));
    assert!(!outdated("1.0", "unknown"));
}

#[test]
fn a_check_is_due_once_a_day() {
    let day = 24 * 60 * 60;
    assert!(run::is_due(0, 1_000));
    assert!(!run::is_due(1_000, 1_060));
    assert!(run::is_due(1_000, 1_000 + day));
    assert!(run::is_due(5_000, 1_000));
}

async fn put(root: &Path, version: &str, fill: bool, starts: bool) -> Result<Owned, String> {
    install::install(
        root,
        "tool",
        version,
        |dir| async move {
            std::fs::write(dir.join("half"), "x").unwrap();
            if !fill {
                return Err("download broke".to_owned());
            }
            let exe = dir.join("tool.exe");
            std::fs::write(&exe, "new").unwrap();
            Ok(exe)
        },
        |exe| async move {
            assert!(exe.is_file());
            starts.then_some(()).ok_or("no answer".to_owned())
        },
    )
    .await
}

#[tokio::test]
async fn a_failed_update_keeps_the_working_copy() {
    let root = Folder::new("failed");
    let mut saved = Saved::default();
    let first = put(&root.0, "1.0.0", true, true).await.unwrap();
    install::make_current(&root.0, &mut saved, "tool", first).unwrap();
    assert_eq!(
        put(&root.0, "2.0.0", false, true).await.unwrap_err(),
        "download broke"
    );
    assert_eq!(
        put(&root.0, "2.0.0", true, false).await.unwrap_err(),
        "no answer"
    );
    assert!(put(&root.0, "../../1", true, true).await.is_err());
    assert!(!root.0.join("tool/2.0.0").exists());
    let read = load(&root.0);
    assert_eq!(read, saved);
    assert_eq!(read.owned["tool"].version, "1.0.0");
    assert!(root.0.join(&read.owned["tool"].program).is_file());
}

#[tokio::test]
async fn only_the_current_version_stays() {
    let root = Folder::new("sweep");
    let mut saved = Saved::default();
    for version in ["1.0.0", "1.1.0"] {
        let owned = put(&root.0, version, true, true).await.unwrap();
        install::make_current(&root.0, &mut saved, "tool", owned).unwrap();
    }
    root.file("other/1.0.0/other.exe", "x");
    assert!(install::sweep(&root.0, "tool", &saved));
    assert!(!root.0.join("tool/1.0.0").exists());
    assert!(root.0.join("tool/1.1.0/tool.exe").is_file());
    assert!(root.0.join("other/1.0.0/other.exe").is_file());
}

#[test]
fn a_launch_uses_the_owned_copy_while_it_exists() {
    let root = Folder::new("launch");
    let exe = root.file("harness-test-tool/3.0/tool.exe", "x");
    let mut saved = Saved::default();
    saved.owned.insert(
        "harness-test-tool".into(),
        Owned {
            version: "3.0".into(),
            program: "harness-test-tool/3.0/tool.exe".into(),
        },
    );
    save(&root.0, &saved).unwrap();
    publish(&root.0, &load(&root.0));
    let found = crate::agents::resolve_program("harness-test-tool");
    assert_eq!(found.as_deref(), Some(exe.as_path()));
    std::fs::remove_file(&exe).unwrap();
    assert_eq!(crate::agents::resolve_program("harness-test-tool"), None);
    assert!(load(&root.0).owned.is_empty());
}

fn modules(prefix: &str) -> String {
    if cfg!(windows) {
        format!("{prefix}/node_modules")
    } else {
        format!("{prefix}/lib/node_modules")
    }
}

#[test]
fn only_the_known_package_counts_as_an_old_copy() {
    let root = Folder::new("npm");
    let manifest = format!(
        "{}/@agentclientprotocol/codex-acp/package.json",
        modules("npm")
    );
    root.file(&manifest, r#"{"version":"2.8.0"}"#);
    root.file(
        &format!("{}/@openai/codex/package.json", modules("npm")),
        "{}",
    );
    let bin = root.0.join(if cfg!(windows) { "npm" } else { "npm/bin" });
    let places = Places {
        path: vec![bin.clone(), root.0.join("empty"), bin],
        agy: None,
        tools: root.0.join("tools"),
    };
    let found = find(known("codex-acp"), &places);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].version.as_deref(), Some("2.8.0"));
    assert_eq!(found[0].place(), root.0.join("npm"));
    assert!(!found[0].ours);
    assert_eq!(find(known("claude-agent-acp"), &places), Vec::new());
    assert_eq!(find(known("agy"), &places), Vec::new());
}

#[tokio::test]
async fn removing_agy_leaves_a_starter_and_nothing_else_changes() {
    let root = Folder::new("agy");
    let name = if cfg!(windows) { "agy.exe" } else { "agy" };
    let agy = root.file(&format!("bin/{name}"), "program");
    let neighbour = root.file("bin/other.txt", "keep");
    let owned = root.file("own/agy.exe", "new");
    let places = Places {
        path: Vec::new(),
        agy: Some(agy.clone()),
        tools: root.0.join("tools"),
    };
    let found = find(known("agy"), &places);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].what, What::Agy(agy.clone()));
    remove(&found[0], &owned).await.unwrap();
    assert!(neighbour.is_file() && owned.is_file());
    let starter = if cfg!(windows) {
        agy.with_extension("cmd")
    } else {
        agy
    };
    assert!(std::fs::read_to_string(&starter)
        .unwrap()
        .contains("agy.exe"));
    assert_eq!(find(known("agy"), &places), Vec::new());
    old::refresh_starter(&places, &root.file("own2/agy.exe", "newer"));
    assert!(std::fs::read_to_string(&starter).unwrap().contains("own2"));
}

async fn wait(hub: &crate::Hub, what: &str, done: impl Fn(&AgentUpdates) -> bool) -> AgentUpdates {
    for _ in 0..300 {
        let now = run::run(hub, AgentStoreOp::Updates).await;
        if done(&now) {
            return now;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    panic!("{what}: {:#?}", run::run(hub, AgentStoreOp::Updates).await);
}

/// Real downloads into a throwaway home (about 1.2 GB): `cargo test -p harness-agent-hub real_update -- --ignored`.
/// Needs the built-in agents on PATH; they are read, never changed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads the real agents"]
async fn real_update_waits_for_the_running_turn() {
    let root = Folder::new("real");
    let mut config = crate::HubConfig::from_env().unwrap();
    config.home.clone_from(&root.0);
    config.load_agents_file = false;
    config.agents = crate::agents::builtin_agents();
    let hub = crate::Hub::start(config).await.unwrap();
    let codex = AgentId::new("codex");
    let busy = hub.ctx.pool.acquire(&codex, false).await.unwrap();
    let before = busy.agent_info().1;
    run::run(&hub, AgentStoreOp::CheckUpdates).await;
    let state = |list: &AgentUpdates, id: &str| {
        list.agents
            .iter()
            .find(|a| a.id.as_str() == id)
            .map(|a| a.state)
    };
    let list = wait(&hub, "codex waits", |l| {
        state(l, "codex") == Some(AgentUpdateState::Waiting)
    })
    .await;
    assert!(list.error.is_none(), "{:?}", list.error);
    assert!(!busy.is_closed(), "the running turn lost its process");
    hub.ctx.pool.release(&codex, busy.generation()).await;
    let list = wait(&hub, "all current", |l| {
        ["claude-code", "codex", "agy"]
            .iter()
            .all(|id| state(l, id) == Some(AgentUpdateState::UpToDate))
    })
    .await;
    println!("{list:#?}");
    let next = hub.ctx.pool.acquire(&codex, false).await.unwrap();
    println!("codex {before:?} -> {:?}", next.agent_info().1);
    assert_ne!(before, next.agent_info().1);
    assert!(!list.old.is_empty() && !list.remove_old);
    hub.ctx.pool.shutdown_all().await;
}
