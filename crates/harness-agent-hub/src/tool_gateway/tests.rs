#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use harness_agent_config::{McpServer, McpTransport};
use serde_json::{json, Value};

use super::Gateway;

const FAKE: &str = "HARNESS_TEST_FAKE_MCP";

/// Not a real test: when `FAKE` is set, this test binary acts as an MCP server with 300 tools (used below).
#[test]
fn fake_mcp_server() {
    if std::env::var_os(FAKE).is_none() {
        return;
    }
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    // libtest already printed "test … " without a newline on this line.
    writeln!(out).unwrap();
    for line in stdin.lock().lines() {
        let Ok(request) = serde_json::from_str::<Value>(&line.unwrap()) else {
            continue;
        };
        let Some(id) = request.get("id").cloned() else {
            continue;
        };
        let result = match request["method"].as_str().unwrap_or_default() {
            "initialize" => json!({"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}}),
            "tools/list" => {
                let page = request["params"]["cursor"].as_u64().unwrap_or(0);
                let tools: Vec<Value> = (page * 150..page * 150 + 150)
                    .map(|i| json!({"name": format!("tool_{i}"), "description": format!("does thing {i}"),
                        "inputSchema": {"type": "object"}}))
                    .collect();
                let next = if page == 0 { json!(1) } else { Value::Null };
                json!({"tools": tools, "nextCursor": next})
            }
            "tools/call" => json!({"content": [{"type": "text",
                "text": format!("ran {} with {}", request["params"]["name"], request["params"]["arguments"])}]}),
            _ => json!({}),
        };
        writeln!(
            out,
            "{}",
            json!({"jsonrpc": "2.0", "id": id, "result": result})
        )
        .unwrap();
        out.flush().unwrap();
    }
    std::process::exit(0);
}

fn fake_server(name: &str) -> McpServer {
    let exe = std::env::current_exe().unwrap();
    McpServer {
        name: name.into(),
        transport: McpTransport::Stdio,
        command: Some(exe.to_string_lossy().into_owned()),
        args: vec![
            "--exact".into(),
            "tool_gateway::tests::fake_mcp_server".into(),
            "--nocapture".into(),
            "--test-threads=1".into(),
        ],
        env: BTreeMap::from([(FAKE.to_owned(), "1".to_owned())]),
        url: None,
        headers: BTreeMap::new(),
        enabled: None,
        startup_timeout_sec: None,
        tool_timeout_sec: None,
        agents: Vec::new(),
        extra: serde_json::Map::new(),
    }
}

fn call(gateway: &mut Gateway, tool: &str, arguments: &Value) -> Value {
    let reply = gateway
        .handle(&json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments}}))
        .unwrap();
    reply["result"].clone()
}

#[test]
fn agent_sees_two_tools_and_reaches_all_three_hundred() {
    let mut gateway = Gateway::new(vec![fake_server("big")]);
    let list = gateway
        .handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}))
        .unwrap();
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(names, ["find_tools", "call_tool"]);
    // No server starts until a tool is needed.
    assert!(gateway.live.is_empty());

    let found = call(&mut gateway, "find_tools", &json!({"query": "tool_299"}));
    let found: Value = serde_json::from_str(found["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(found["tools"][0]["tool"], "tool_299");
    assert_eq!(found["tools"][0]["server"], "big");
    assert_eq!(gateway.live["big"].tools.len(), 300);

    let ran = call(
        &mut gateway,
        "call_tool",
        &json!({"server": "big", "tool": "tool_299", "arguments": {"x": 1}}),
    );
    let text = ran["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("tool_299") && text.contains("\"x\":1"),
        "{text}"
    );
}

#[test]
fn bad_calls_are_tool_errors_not_crashes() {
    let mut broken = fake_server("broken");
    broken.command = Some("harness-no-such-command-xyz".into());
    let mut gateway = Gateway::new(vec![broken]);
    let unknown = call(
        &mut gateway,
        "call_tool",
        &json!({"server": "nope", "tool": "t"}),
    );
    assert_eq!(unknown["isError"], true);
    let down = call(
        &mut gateway,
        "call_tool",
        &json!({"server": "broken", "tool": "t"}),
    );
    assert_eq!(down["isError"], true);
    let found = call(&mut gateway, "find_tools", &json!({"query": "x"}));
    let found: Value = serde_json::from_str(found["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(found["unavailable"]["broken"].is_string());
}

#[test]
fn name_matches_rank_above_description_matches() {
    let words = vec!["deploy".to_owned()];
    let named = json!({"name": "application-deploy", "description": ""});
    let described = json!({"name": "other", "description": "deploy things"});
    assert!(super::score(&named, "s", &words) > super::score(&described, "s", &words));
}

fn temp_home(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("harness-gw-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn parsed(result: &Value) -> Value {
    assert_eq!(result["isError"], false, "{result}");
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn setup_tools_add_test_disable_and_remove_without_restart() {
    let home = temp_home("setup");
    let mut gateway = Gateway::from_home(&home, "codex");
    let list = gateway
        .handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}))
        .unwrap();
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(
        names.contains(&"mcp_add") && names.contains(&"mcp_reload"),
        "{names:?}"
    );

    let missing = call(
        &mut gateway,
        "mcp_add",
        &json!({"name": "fs", "template": "filesystem"}),
    );
    assert_eq!(missing["isError"], true);
    assert!(missing["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("folder"));
    let reserved = call(
        &mut gateway,
        "mcp_add",
        &json!({"name": "harness-memory", "command": "x"}),
    );
    assert_eq!(reserved["isError"], true);

    let fake = fake_server("big");
    let added = parsed(&call(
        &mut gateway,
        "mcp_add",
        &json!({"name": "big", "command": fake.command, "args": fake.args, "env": {FAKE: "1"}}),
    ));
    assert_eq!(added["test"]["ok"], true, "{added}");
    assert_eq!(added["test"]["tools"], 300);
    let found = parsed(&call(
        &mut gateway,
        "find_tools",
        &json!({"query": "tool_299"}),
    ));
    assert_eq!(found["tools"][0]["server"], "big");

    let listed = parsed(&call(&mut gateway, "mcp_servers", &json!({})));
    assert_eq!(listed["servers"][0]["env"][FAKE], "***");
    assert_eq!(listed["servers"][0]["status"], "running");
    // Updating with the mask keeps the stored secret.
    let kept = parsed(&call(
        &mut gateway,
        "mcp_add",
        &json!({"name": "big", "env": {FAKE: "***"}}),
    ));
    assert_eq!(kept["test"]["ok"], true, "{kept}");

    parsed(&call(
        &mut gateway,
        "mcp_enable",
        &json!({"name": "big", "enabled": false}),
    ));
    assert!(gateway.servers.is_empty() && gateway.live.is_empty());
    parsed(&call(
        &mut gateway,
        "mcp_enable",
        &json!({"name": "big", "enabled": true}),
    ));
    let saved = std::fs::read_to_string(home.join("mcp.json")).unwrap();

    parsed(&call(&mut gateway, "mcp_remove", &json!({"name": "big"})));
    assert_eq!(gateway.servers.len(), 0);
    // A hand edit of mcp.json is picked up by the next find_tools, no reload call needed.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(home.join("mcp.json"), saved).unwrap();
    let found = parsed(&call(
        &mut gateway,
        "find_tools",
        &json!({"query": "tool_7"}),
    ));
    assert_eq!(found["tools"][0]["server"], "big", "{found}");
    drop(gateway);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn templates_fill_placeholders() {
    let mut server = super::templates::server("github").unwrap();
    assert_eq!(super::templates::unfilled(&server), ["token"]);
    let values = json!({"token": "abc"});
    super::templates::fill(&mut server, values.as_object().unwrap());
    assert_eq!(super::templates::unfilled(&server), Vec::<String>::new());
    assert_eq!(server.headers["Authorization"], "Bearer abc");
}
