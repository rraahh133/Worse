#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write as _;
use std::path::{Path, PathBuf};

use harness_core_api::{StoreKind, StoreSource};

use super::install::{cmd_path, install, package_name};
use super::installed::{InstalledFile, Record};
use super::registry::{archive_kind, plan, valid_id, Agent, ArchiveKind, Index, Plan};

const SAMPLE: &str = r#"{
  "version": "1.0.0",
  "agents": [
    {"id": "tool", "name": "Tool", "version": "1.2.0", "description": "d", "authors": ["A"], "license": "MIT",
     "distribution": {
       "binary": {
         "windows-x86_64": {"archive": "https://github.com/a/b/releases/t.zip", "cmd": "./t.exe", "args": ["acp"], "sha256": "ab"},
         "linux-x86_64": {"archive": "https://github.com/a/b/releases/t.tar.bz2", "cmd": "./t"}
       },
       "npx": {"package": "@scope/tool@1.2.0", "args": ["--acp"]}
     }},
    {"id": "py", "name": "Py", "distribution": {"uvx": {"package": "py-acp==0.1", "env": {"MODEL": "x"}}}},
    {"id": "Bad/Id", "name": "Bad", "distribution": {}}
  ],
  "extensions": []
}"#;

fn sample() -> Index {
    serde_json::from_str(SAMPLE).unwrap()
}

fn agent(index: &Index, id: &str) -> Agent {
    index.agents.iter().find(|a| a.id == id).cloned().unwrap()
}

#[test]
fn registry_parses_and_plans_per_platform() {
    let index = sample();
    let tool = agent(&index, "tool");
    let win = plan(&tool, "windows-x86_64", false).unwrap();
    assert_eq!(win.kind(), StoreKind::Binary);
    assert_eq!(win.host().as_deref(), Some("github.com"));
    assert!(
        plan(&tool, "linux-x86_64", false).is_err(),
        "bz2 is not supported"
    );
    let mac = plan(&tool, "darwin-aarch64", false).unwrap();
    assert!(matches!(mac, Plan::Npx(ref p) if p.args == ["--acp"]));
    let py = agent(&index, "py");
    assert!(plan(&py, "windows-x86_64", false)
        .unwrap_err()
        .contains("uv"));
    assert_eq!(
        plan(&py, "windows-x86_64", true).unwrap().kind(),
        StoreKind::Uvx
    );
    assert!(!valid_id("Bad/Id"));
    assert!(valid_id("github-copilot-cli"));
    assert!(!valid_id("../x"));
}

#[test]
fn download_kinds_and_paths() {
    assert_eq!(archive_kind("https://x/a.ZIP"), ArchiveKind::Zip);
    assert_eq!(archive_kind("https://x/a.tgz?x=1"), ArchiveKind::TarGz);
    assert_eq!(archive_kind("https://x/d?file=muse.exe"), ArchiveKind::Raw);
    assert_eq!(
        cmd_path("./bin\\devin.exe"),
        Some(PathBuf::from("bin").join("devin.exe"))
    );
    assert_eq!(cmd_path("harn.exe"), Some(PathBuf::from("harn.exe")));
    assert_eq!(cmd_path("../evil"), None);
    assert_eq!(cmd_path("/etc/x"), None);
    assert_eq!(
        package_name("@google/gemini-cli@0.72.1"),
        "@google/gemini-cli"
    );
    assert_eq!(package_name("pi-acp@1.0"), "pi-acp");
    assert_eq!(package_name("@scope/name"), "@scope/name");
}

pub(super) fn record(id: &str) -> Record {
    Record {
        id: id.into(),
        name: id.into(),
        version: "1".into(),
        kind: Some(StoreKind::Binary),
        source: StoreSource::Registry,
        program: "p".into(),
        args: Vec::new(),
        env: std::collections::BTreeMap::new(),
        failover: false,
        installed_at: 0,
        dir: None,
    }
}

#[test]
fn reinstall_keeps_user_choices() {
    let mut file = InstalledFile::default();
    let mut first = record("a");
    first.failover = true;
    first.env.insert("KEY".into(), "secret".into());
    file.put(first);
    let mut second = record("a");
    second.version = "2".into();
    file.put(second);
    let kept = file.get("a").unwrap();
    assert_eq!(kept.version, "2");
    assert!(kept.failover);
    assert_eq!(kept.env.get("KEY").map(String::as_str), Some("secret"));
    assert!(
        !format!("{kept:?}").contains("secret"),
        "Debug never prints env values"
    );
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("harness-store-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn zip_with(path: &str, body: &[u8]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut out);
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file(path, options).unwrap();
    zip.write_all(body).unwrap();
    zip.finish().unwrap();
    out.into_inner()
}

/// Serves `body` once per connection on a loopback port; returns the URL.
async fn serve(body: Vec<u8>) -> String {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 2048];
            let _ = socket.read(&mut buf).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(&body).await;
        }
    });
    format!("http://127.0.0.1:{port}/agent.zip")
}

fn binary_agent(url: &str, sha256: &str) -> (Agent, Plan) {
    let json = serde_json::json!({
        "id": "fake", "name": "Fake", "version": "0.1.0",
        "distribution": {"binary": {"any": {"archive": url, "cmd": "./pkg\\fake.exe", "args": ["acp"], "sha256": sha256}}}
    });
    let agent: Agent = serde_json::from_value(json).unwrap();
    let plan = plan(&agent, "any", false).unwrap();
    (agent, plan)
}

#[tokio::test]
async fn binary_install_checks_the_sha_and_unpacks() {
    let bytes = zip_with("pkg/fake.exe", b"exe");
    let sha = crate::tools::fetch::sha256_hex(&bytes);
    let url = serve(bytes).await;
    let store = temp_dir("ok");
    let (agent, plan) = binary_agent(&url, &sha);
    let record = install(&store, &agent, plan, &|_| {}).await.unwrap();
    assert!(Path::new(&record.program).is_file());
    assert!(Path::new(&record.program).starts_with(store.join("bin").join("fake@0_1_0")));
    assert_eq!(record.args, ["acp"]);
    assert_eq!(record.dir.as_deref(), Some("bin/fake@0_1_0"));

    let bad = temp_dir("bad");
    let (agent, plan) = binary_agent(&url, &"00".repeat(32));
    let error = install(&bad, &agent, plan, &|_| {}).await.unwrap_err();
    assert!(error.contains("checksum"), "{error}");
    assert!(
        !bad.join("bin").join("fake@0_1_0").exists(),
        "nothing is installed"
    );
    let _ = std::fs::remove_dir_all(store);
    let _ = std::fs::remove_dir_all(bad);
}
