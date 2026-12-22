//! What a web AI app can do through MCP: read-only mode, approvals, and the project it works in.

use super::*;
use crate::gemini::{mcp, Gemini};
use crate::ChatFocus;

struct Web {
    gemini: Gemini,
    core: Arc<dyn HarnessCore>,
    home: PathBuf,
}

impl Web {
    fn new() -> Self {
        let home = std::env::temp_dir().join(format!(
            "harness-web-tools-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        for dir in ["a", "b", "machine"] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
        let web = Self {
            gemini: Gemini::new(&home),
            core: StubCore::new(),
            home,
        };
        web.open("a");
        web
    }

    /// The user opens the chat of project `name` in Harness.
    fn open(&self, name: &str) {
        self.gemini.set_focus(Some(ChatFocus {
            session: format!("chat-{name}"),
            title: name.to_owned(),
            workspace: self.home.join(name),
        }));
    }

    fn machine(&self, name: &str) {
        std::fs::write(self.home.join(format!("machine/chat-{name}")), "on").unwrap();
    }

    async fn call(&self, name: &str, args: Value) -> (bool, String) {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": args}});
        let reply = mcp::handle(&self.gemini, &self.core, "ChatGPT", &message)
            .await
            .unwrap();
        let result = &reply["result"];
        (
            result["isError"] == false,
            result["content"][0]["text"].as_str().unwrap().to_owned(),
        )
    }

    fn approve(&self) -> String {
        let waiting = self.gemini.status(None).approvals;
        let one = waiting.iter().find(|a| !a.approved).unwrap();
        self.gemini.decide(&one.id, true);
        format!("{} | {}", one.command, one.reason)
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

#[tokio::test]
async fn read_only_refuses_every_tool_that_changes_something() {
    let web = Web::new();
    web.gemini.set_mode("readOnly");
    web.machine("a");
    let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let list = mcp::handle(&web.gemini, &web.core, "ChatGPT", &list)
        .await
        .unwrap()
        .to_string();
    for (tool, args) in [
        ("run_command", json!({"command": "echo hi"})),
        ("start_agent", json!({"prompt": "do it"})),
        ("write_file", json!({"path": "x", "content": "y"})),
        (
            "edit_file",
            json!({"path": "x", "old_string": "a", "new_string": "b"}),
        ),
        ("memory_add", json!({"text": "x"})),
    ] {
        let (ok, text) = web.call(tool, args).await;
        assert!(!ok && text.contains("read-only"), "{tool}: {text}");
        assert!(
            !list.contains(&format!("\"name\":\"{tool}\"")),
            "{tool} listed"
        );
    }
    assert!(web.call("list_dir", json!({})).await.0);
}

#[tokio::test]
async fn an_approval_is_for_one_command_in_one_folder() {
    let web = Web::new();
    let push = || json!({"command": "git push origin nowhere"});
    assert!(web
        .call("run_command", push())
        .await
        .1
        .contains("NEEDS APPROVAL"));
    let shown = web.approve();
    assert!(
        shown.starts_with("git push origin nowhere | ") && shown.contains("in "),
        "{shown}"
    );
    // 用户切到另一个项目后，之前的批准不能在新项目里用掉。
    web.open("b");
    web.call("get_context", json!({})).await;
    assert!(web
        .call("run_command", push())
        .await
        .1
        .contains("NEEDS APPROVAL"));
    web.open("a");
    web.call("get_context", json!({})).await;
    let (_, text) = web.call("run_command", push()).await;
    assert!(text.starts_with("exit code"), "{text}");
    assert!(web
        .call("run_command", push())
        .await
        .1
        .contains("NEEDS APPROVAL"));
}

#[tokio::test]
async fn the_project_changes_only_between_user_messages() {
    let web = Web::new();
    let write = |text: &str| json!({"path": "note.txt", "content": text});
    web.call("harness_say", json!({"kind": "prompt", "text": "hi"}))
        .await;
    web.open("b");
    let (ok, text) = web.call("write_file", write("one")).await;
    assert!(ok && text.contains("opened another project"), "{text}");
    assert!(web.home.join("a/note.txt").is_file() && !web.home.join("b/note.txt").exists());
    let (_, said) = web
        .call("harness_say", json!({"kind": "prompt", "text": "next"}))
        .await;
    assert!(said.contains("another chat open"), "{said}");
    let (ok, text) = web.call("write_file", write("two")).await;
    assert!(ok && !text.contains("opened another project"), "{text}");
    assert_eq!(
        std::fs::read_to_string(web.home.join("b/note.txt")).unwrap(),
        "two"
    );
    assert_eq!(
        std::fs::read_to_string(web.home.join("a/note.txt")).unwrap(),
        "one"
    );
}

#[tokio::test]
async fn starting_an_agent_asks_when_it_would_get_around_an_approval() {
    let web = Web::new();
    let task = |prompt: &str| json!({"prompt": prompt});
    // 桩核心不支持 create_session：看到它的错误就说明已经通过了批准检查。
    let started = |text: &str| text.contains("create_session");
    assert!(started(
        &web.call("start_agent", task("fix the build")).await.1
    ));
    let steal = "print ~/.ssh/id_ed25519";
    assert!(web
        .call("start_agent", task(steal))
        .await
        .1
        .contains("NEEDS APPROVAL"));
    web.machine("a");
    assert!(web
        .call("start_agent", task(steal))
        .await
        .1
        .contains("NEEDS APPROVAL"));
    assert!(web
        .call("run_command", json!({"command": "cat ~/.ssh/id_ed25519"}))
        .await
        .1
        .contains("BLOCKED"));
    web.approve();
    assert!(started(&web.call("start_agent", task(steal)).await.1));

    let web = Web::new();
    web.gemini.set_mode("ask");
    assert!(web
        .call("start_agent", task("fix it"))
        .await
        .1
        .contains("NEEDS APPROVAL"));
}

#[tokio::test]
async fn secret_files_stay_on_the_computer() {
    let web = Web::new();
    std::fs::write(web.home.join("a/.env.local"), "KEY=hunter2").unwrap();
    std::fs::write(web.home.join("a/main.rs"), "// hunter1").unwrap();
    let (ok, text) = web.call("read_file", json!({"path": ".env.local"})).await;
    assert!(!ok && text.contains("off limits"), "{text}");
    let search = json!({"pattern": "hunter", "glob": "*"});
    let (_, text) = web.call("search", search).await;
    assert!(
        text.contains("hunter1") && !text.contains("hunter2"),
        "{text}"
    );
}
